//! A call channel's call, kept live (§9.8): `call.started`,
//! `call.participant` and `call.ended` change the `call` of the channel's
//! kept record ([`super::call_record`]), which the window reads. Calls in
//! private conversations (§9.7) are not followed: Postrinch shows only who
//! is in a call channel's call.
//!
//! Call events carry no cursor, so none missed while a socket was down is
//! replayed. Home's session reads every place again on connecting (its
//! refresh); any other provider's session reads its call channels again
//! (`Live::reread_calls`) once it has subscribed them.

use postrinch_ofscp::ofscp_core::LocalId;
use postrinch_ofscp::ofscp_core::wire::{
    CallParticipant, CallScope, CallScopeIds, CallSummaryParticipant,
};
use postrinch_ofscp::ofscp_core::ws::{self, CallEnded, CallParticipantEvent, ParticipantChange};

use postrinch_ofscp::http::Client;
use postrinch_store::PlaceKind;

use super::LiveEvent;
use super::call_record::{CallChange, apply, carried, is_call_channel};
use super::session::{Live, ends_session};
use crate::SocialResult;
use crate::uris::{ChannelAt, parse_channel_uri};

/// A call event, and the channel it is of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CallEvent {
    pub group: LocalId,
    pub channel: LocalId,
    pub change: CallChange,
}

impl CallEvent {
    /// What `call.started` says; `None` for a direct call's.
    pub(crate) fn started(event: ws::CallEvent) -> Option<Self> {
        let call = event.call;
        let CallScope::Channel {
            group_id,
            channel_id,
        } = call.scope
        else {
            return None;
        };
        let at = serde_json::to_value(call.started_at).expect("a timestamp always serializes");
        Some(Self {
            group: group_id,
            channel: channel_id,
            change: CallChange::Started {
                id: call.id,
                by: call.started_by,
                at,
                participants: call.participants.iter().map(summarized).collect(),
            },
        })
    }

    /// What `call.participant` says; `None` for a direct call's, or for a
    /// change this version does not know.
    pub(crate) fn participant(event: CallParticipantEvent) -> Option<Self> {
        let (group, channel) = channel_of(event.scope)?;
        let call = event.call_id;
        let change = match event.state {
            ParticipantChange::Joined | ParticipantChange::Updated => CallChange::Joined {
                call,
                participant: summarized(&event.participant),
            },
            ParticipantChange::Left => CallChange::Left {
                call,
                user: event.participant.user,
            },
            _ => return None,
        };
        Some(Self {
            group,
            channel,
            change,
        })
    }

    /// What `call.ended` says; `None` for a direct call's.
    pub(crate) fn ended(event: CallEnded) -> Option<Self> {
        let (group, channel) = channel_of(event.scope)?;
        Some(Self {
            group,
            channel,
            change: CallChange::Ended {
                call: event.call_id,
            },
        })
    }
}

/// The group and channel of a channel call's ids; `None` for a direct
/// call's.
fn channel_of(scope: CallScopeIds) -> Option<(LocalId, LocalId)> {
    match scope {
        CallScopeIds {
            group_id: Some(group),
            channel_id: Some(channel),
            dm_id: None,
        } => Some((group, channel)),
        _ => None,
    }
}

/// A participant as a call summary gives one (§9.6).
fn summarized(p: &CallParticipant) -> CallSummaryParticipant {
    CallSummaryParticipant {
        user: p.user.clone(),
        muted: p.muted,
        deafened: p.deafened,
        camera: p.camera,
        screen: p.screen,
    }
}

impl Live<'_> {
    /// Keep what a call event says in its channel's record, and tell the
    /// window the place changed. A channel not kept here is passed over.
    ///
    /// Done holding the account, as a sync is: a sync keeps each channel
    /// whole as it read it, so an event kept while one runs could be
    /// written over with what the channel was before it. Held, the event
    /// waits for the sync to end and lands on what it kept.
    pub(super) async fn call(&self, event: CallEvent) -> SocialResult<()> {
        let place = self.channel(&event.group, &event.channel);
        let _held = self.cx.social.hold(self.cx.identity.actor()).await;
        let (account, id) = (self.cx.actor(), place.clone());
        let change = event.change;
        let changed = self
            .cx
            .social
            .blocking(move |store| {
                // Only what changes something is written (docs/ofscp.md,
                // "Duplicates").
                store.change_social_place_if(&account, &id, |p| apply(&mut p.object, &change))
            })
            .await?;
        if changed {
            self.cx.tell(LiveEvent::Place {
                account: self.cx.actor(),
                place,
            });
        }
        Ok(())
    }

    /// Read again the call of every call channel of this session's
    /// provider kept here. Call events carry no cursor, so nothing replays
    /// those missed while the socket was down; only home's sessions read
    /// every place again on connecting (its refresh). Called once the
    /// places are subscribed, so what changes after the read arrives as
    /// events, kept after it.
    ///
    /// A channel that cannot be read is left as it is kept: the next
    /// connect or sync reads it again. An error only when the session must
    /// end.
    pub(super) async fn reread_calls(&self) -> SocialResult<()> {
        let account = self.cx.actor();
        let places = self
            .cx
            .social
            .blocking(move |store| store.social_places(&account))
            .await?;
        let client = self.cx.client();
        for place in places {
            if place.kind != PlaceKind::Channel || !is_call_channel(&place.object) {
                continue;
            }
            let Some(at) = parse_channel_uri(&place.id) else {
                continue;
            };
            if at.authority != self.cx.authority {
                continue;
            }
            match self.reread_call(&client, &place.id, &at).await {
                Err(error) if ends_session(&error) => return Err(error),
                Err(error) => {
                    tracing::warn!(provider = %self.cx.authority, place = %place.id, %error, "a call channel was not read again");
                }
                Ok(()) => {}
            }
        }
        Ok(())
    }

    /// Read channel `at` (kept as `id`) again and keep its call, holding
    /// the account as a sync does, so neither writes over the other with
    /// what it read before.
    async fn reread_call(&self, client: &Client, id: &str, at: &ChannelAt) -> SocialResult<()> {
        let _held = self.cx.social.hold(self.cx.identity.actor()).await;
        let read = client.channel(&at.group, &at.channel).await;
        let channel = self.cx.checked(client, read).await?;
        let Some(call) = channel.call else {
            return Ok(());
        };
        let call = serde_json::to_value(call).expect("a call always serializes");
        let (account, place) = (self.cx.actor(), id.to_owned());
        let changed = self
            .cx
            .social
            .blocking(move |store| {
                store.change_social_place_if(&account, &place, |p| {
                    let mut fresh = p.object.clone();
                    let Some(object) = fresh.as_object_mut() else {
                        return false;
                    };
                    object.insert("call".to_owned(), call);
                    let fresh = carried(&p.object, fresh);
                    if fresh == p.object {
                        return false;
                    }
                    p.object = fresh;
                    true
                })
            })
            .await?;
        if changed {
            self.cx.tell(LiveEvent::Place {
                account: self.cx.actor(),
                place: id.to_owned(),
            });
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "calls_tests.rs"]
mod tests;
