//! Subscribing what a provider hosts for the account, each place from
//! its stored cursor (§7.1 "Resuming after a disconnect").

use std::collections::{BTreeMap, BTreeSet};

use postrinch_ofscp::ofscp_core::ws::{Subscribe, Subscribed};
use postrinch_ofscp::ofscp_core::{DmId, LocalId};
use postrinch_ofscp::ws::RequestError;
use postrinch_store::PlaceKind;

use super::backfill::{Filled, backfill};
use super::session::{Live, ends_session};
use crate::SocialResult;
use crate::conversations::sent_provider;
use crate::uris::parse_channel_uri;

/// A place as a session subscribes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Scope {
    /// A channel of the session's provider.
    Channel {
        place: String,
        group: LocalId,
        channel: LocalId,
    },
    /// A private conversation, at home (§7.4: a `dmId` may be subscribed,
    /// and resumed, as a channel is).
    Conversation { place: String, dm: DmId },
    /// A private conversation, at the other person's provider, which holds
    /// the messages the person sent: subscribed by `dmId` there for their
    /// edits, deletes and reactions (§7.4 *Following your sent messages
    /// on the counterparty's provider*). It resumes from its own cursor.
    Sent { place: String, dm: DmId },
}

impl Scope {
    /// The place's id in the store.
    pub(crate) fn place(&self) -> &str {
        match self {
            Scope::Channel { place, .. }
            | Scope::Conversation { place, .. }
            | Scope::Sent { place, .. } => place,
        }
    }
}

/// A place the provider hosts, with the cursor it resumes from.
struct Hosted {
    scope: Scope,
    cursor: Option<String>,
}

impl Live<'_> {
    /// Subscribe every place the provider hosts that is not subscribed,
    /// from its cursor, and unsubscribe what it no longer hosts. A place
    /// the provider answers `truncated` for, or with no cursor yet, is
    /// backfilled over REST (§7.2); those are given back.
    pub(crate) async fn resubscribe(&mut self) -> SocialResult<Vec<String>> {
        let hosted = self.hosted().await?;
        let dropped: Vec<LocalId> = self
            .subscribed
            .keys()
            .filter(|id| !hosted.contains_key(*id))
            .cloned()
            .collect();
        if !dropped.is_empty() {
            match self.conn.unsubscribe(dropped.clone()).await {
                Ok(_) => {}
                // Not subscribed there any more anyway.
                Err(RequestError::Rejected(error)) => {
                    tracing::info!(provider = %self.cx.authority, %error.message, "unsubscribe refused");
                }
                Err(error) => return Err(error.into()),
            }
            for id in &dropped {
                self.subscribed.remove(id);
            }
        }
        let new: Vec<(&LocalId, &Hosted)> = hosted
            .iter()
            .filter(|(id, _)| !self.subscribed.contains_key(*id) && !self.revoked.contains(*id))
            .collect();
        let mut to_backfill = Vec::new();
        let batch = self.cx.social.live.options.subscribe_batch.max(1);
        for chunk in new.chunks(batch) {
            let since: BTreeMap<LocalId, String> = chunk
                .iter()
                .filter_map(|(id, h)| h.cursor.clone().map(|c| ((*id).clone(), c)))
                .collect();
            let subscribe = Subscribe {
                channels: chunk.iter().map(|(id, _)| (*id).clone()).collect(),
                include: None,
                since: (!since.is_empty()).then_some(since),
            };
            let ack = match self.conn.subscribe(subscribe).await {
                Ok(ack) => ack,
                // None of the batch could be subscribed: gone, not readable,
                // or over the provider's limit. The next refresh tries again;
                // one waiting for its backfill is tried again sooner, as its
                // new messages wait with it.
                Err(RequestError::Rejected(error)) => {
                    tracing::warn!(provider = %self.cx.authority, code = %error.code, %error.message, "subscribe refused");
                    if chunk
                        .iter()
                        .any(|(_, h)| self.unfilled.contains(h.scope.place()))
                    {
                        self.retry_later();
                    }
                    continue;
                }
                Err(error) => return Err(error.into()),
            };
            let truncated: BTreeSet<LocalId> =
                ack.truncated.unwrap_or_default().into_iter().collect();
            for id in ack.channels {
                *self.unreached.entry(id.clone()).or_default() += 1;
                let Some(found) = hosted.get(&id) else {
                    continue;
                };
                if found.cursor.is_none() || truncated.contains(&id) {
                    to_backfill.push((id.clone(), found.scope.clone()));
                } else {
                    // Its cursor is from before any gap, and the replay
                    // from it is whole.
                    self.unfilled.remove(found.scope.place());
                }
                self.subscribed.insert(id, found.scope.clone());
            }
        }
        let mut backfilled = Vec::new();
        for (id, scope) in to_backfill {
            match backfill(self.cx, &scope).await {
                Ok(Filled::Whole) => {
                    self.unfilled.remove(scope.place());
                    backfilled.push(scope.place().to_owned());
                }
                // Not subscribed, so no event moves it past what is missing
                // (`Live::arrival`), until a refresh or a connection tries
                // again.
                Ok(Filled::Gone) => {
                    self.unfilled.remove(scope.place());
                    self.let_go(id).await?;
                }
                Err(error) if ends_session(&error) => return Err(error),
                // Left unsubscribed and unfilled, so no event (a private
                // message comes subscribed or not, §7.4; others may be
                // queued already) keeps a new message or moves its cursor
                // past what is missing. It is tried again from where it was
                // after the longest backoff (or sooner, on a refresh).
                Err(error) => {
                    tracing::warn!(provider = %self.cx.authority, place = %scope.place(), %error, "not backfilled");
                    self.unfilled.insert(scope.place().to_owned());
                    self.retry_later();
                    self.let_go(id).await?;
                }
            }
        }
        Ok(backfilled)
    }

    /// The events came to the provider's answer to a subscription: what
    /// comes now is after it.
    pub(crate) fn reached(&mut self, ack: &Subscribed) {
        for id in &ack.channels {
            match self.unreached.get_mut(id) {
                Some(left) if *left > 1 => *left -= 1,
                _ => {
                    self.unreached.remove(id);
                }
            }
        }
    }

    /// Whether an event of `place` follows on from all that came before
    /// it: the place is subscribed, and the event came after that.
    pub(super) fn follows(&self, place: &str) -> bool {
        self.subscribed
            .iter()
            .any(|(id, scope)| scope.place() == place && !self.unreached.contains_key(id))
    }

    /// Unsubscribe a place, so that it is subscribed again from where it
    /// was.
    async fn let_go(&mut self, id: LocalId) -> SocialResult<()> {
        self.subscribed.remove(&id);
        match self.conn.unsubscribe(vec![id]).await {
            Ok(_) | Err(RequestError::Rejected(_)) => Ok(()),
            Err(error) => Err(error.into()),
        }
    }

    /// Try the places that wait for a backfill again after the longest
    /// backoff, unless a try is due sooner.
    fn retry_later(&mut self) {
        let wait = self.cx.social.live.options.max_backoff;
        self.retry_at
            .get_or_insert(tokio::time::Instant::now() + wait);
    }

    /// The places the account keeps that this provider hosts, by the id
    /// the provider knows them by: the channels on it, at home the private
    /// conversations, and elsewhere the conversations with its users,
    /// which hold what the person sent them.
    async fn hosted(&self) -> SocialResult<BTreeMap<LocalId, Hosted>> {
        let account = self.cx.actor();
        let me = self.cx.identity.actor().clone();
        let places = self
            .cx
            .social
            .blocking(move |store| store.social_places(&account))
            .await?;
        let mut hosted = BTreeMap::new();
        for place in places {
            let cursor = place.cursors.live.clone();
            match place.kind {
                PlaceKind::Channel => {
                    let Some(at) = parse_channel_uri(&place.id) else {
                        continue;
                    };
                    if at.authority != self.cx.authority {
                        continue;
                    }
                    let scope = Scope::Channel {
                        place: place.id,
                        group: at.group,
                        channel: at.channel.clone(),
                    };
                    hosted.insert(at.channel, Hosted { scope, cursor });
                }
                PlaceKind::Conversation if self.cx.is_home() => {
                    let (Ok(dm), Ok(id)) = (DmId::parse(&place.id), LocalId::new(&place.id)) else {
                        continue;
                    };
                    let scope = Scope::Conversation {
                        place: place.id,
                        dm,
                    };
                    hosted.insert(id, Hosted { scope, cursor });
                }
                PlaceKind::Conversation
                    if sent_provider(&place, &me).as_ref() == Some(&self.cx.authority) =>
                {
                    let (Ok(dm), Ok(id)) = (DmId::parse(&place.id), LocalId::new(&place.id)) else {
                        continue;
                    };
                    let cursor = place.cursors.sent.clone();
                    let scope = Scope::Sent {
                        place: place.id,
                        dm,
                    };
                    hosted.insert(id, Hosted { scope, cursor });
                }
                PlaceKind::Conversation => {}
            }
        }
        Ok(hosted)
    }
}
