//! The outbox (docs/ofscp.md, "Outbox"; the plan's PRs 10 and 11): the changes
//! the commands queue in the store ([`postrinch_store::SocialChange`]),
//! sent to their providers.
//!
//! A pass ([`Social::send_outbox`]) goes through an account's queue in
//! the order the changes were made:
//!
//! - **In order, per place.** A change that fails for now (the provider
//!   cannot be reached, or fails) is tried again later, and the changes
//!   after it in its place wait for it; other places go on. Profile changes
//!   keep their order the same way, among themselves.
//! - **Files first.** A post or edit's files are uploaded before it
//!   ([`upload`]), each kept with the queued change as it goes up, so a
//!   retry uploads only what is not up yet (or what went up too long
//!   ago for its provider to keep). A draft's files go up as they join
//!   its tray ([`tray`]); a post sent from it carries what is up, and
//!   waits for what is still going up rather than uploading it again. A change whose files are not
//!   all up is not sent, and holds back its place; a failed upload is not
//!   an attempt, and the change can still be taken back.
//! - **Refused for good** (a `403`, a `400`, a `404` for an edit of what
//!   is gone): the change is kept, with why, for the person to give up,
//!   and holds back nothing; it is not tried again.
//! - **Retries are safe.** The queue is in the store, so it survives a
//!   dropped connection and a restart. A change is marked tried before
//!   its request goes, and each request is signed afresh. A post carries
//!   its client id as `clientMessageId`; whether its first send reached
//!   the provider or not, its provider's copy is matched to it by that id
//!   (a repeat is answered `200` with the first copy), and keeping the
//!   copy settles the queued post ([`send`]).
//! - **What each provider answers is kept** as the live engine keeps
//!   events ([`crate::live::apply`]): a sent message, an edit, a
//!   tombstone, a message's reactions read again.
//!
//! A live account runs passes by itself ([`run`]): when it goes live, when
//! told there is more ([`Social::outbox_changed`]), when a session catches
//! up after connecting, and again with backoff while a change fails.
//!
//! The profile, a change of no place, goes home, its picture uploaded
//! first ([`profile`]). Notices settings are queued by the commands but
//! sent by the engine of that feature (the plan's row 22): a pass leaves
//! them queued and untried.

mod content;
mod marks;
pub(crate) mod outcome;
mod profile;
pub(crate) mod run;
mod send;
mod target;
pub(crate) mod tray;
mod upload;

use std::collections::HashSet;
use std::time::Duration;

use postrinch_ofscp::ofscp_core::Actor;
use postrinch_store::{
    ContentKind, SocialChange, SocialOutboxEntry, SocialPlace, social_account_key,
};

use crate::live::{Control, LiveEvent};
use crate::{Social, SocialResult, parse_actor};
use content::NotReady;
use outcome::Outcome;
use send::{Going, Sender, settled};
use target::Target;
use upload::Uploaded;

pub use tray::{DraftFileUpload, DraftUploadState};

/// What a pass over an account's outbox did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Sent {
    /// Changes their providers took: gone from the outbox.
    pub sent: usize,
    /// Changes that failed for now, to be tried again: their requests,
    /// or the uploads of their files.
    pub failed: usize,
    /// Changes their providers refused for good, kept for the person.
    pub refused: usize,
    /// Changes waiting for their files to be uploaded.
    pub waiting: usize,
    /// The longest wait a failing provider asked for (`Retry-After`).
    pub retry_after: Option<Duration>,
}

/// What `entry`'s order is kept in: its place, or the profile, so an
/// older change tried again never lands over a newer one. `None` for a
/// change nothing need wait for.
fn lane(entry: &SocialOutboxEntry) -> Option<String> {
    match entry.change {
        // Not a place's id.
        SocialChange::Profile(_) => Some("profile:".into()),
        _ => entry.place.clone(),
    }
}

impl Social {
    /// Send `actor`'s queued changes, as far as they go now (see the
    /// module's docs). Passes over one account run one at a time.
    pub async fn send_outbox(&self, actor: &str) -> SocialResult<Sent> {
        self.send_outbox_of(&parse_actor(actor)?).await
    }

    /// Say that `actor`'s outbox has new changes: a live account sends
    /// them now. Nothing happens for an account that is not live; its
    /// changes go when it is, or by [`Social::send_outbox`].
    pub fn outbox_changed(&self, actor: &str) {
        if let Ok(actor) = parse_actor(actor) {
            let key = social_account_key(&actor.to_string());
            self.live.control(&key, Control::Outbox);
        }
    }

    pub(crate) async fn send_outbox_of(&self, actor: &Actor) -> SocialResult<Sent> {
        let _pass = self
            .passes
            .hold(social_account_key(&actor.to_string()))
            .await;
        let account = self.account(actor).await?;
        let identity = self.identity(&account).await?;
        let name = account.actor.clone();
        let entries = self
            .blocking(move |store| store.social_outbox(&name))
            .await?;
        let sender = Sender {
            social: self,
            identity: &identity,
        };
        let mut sent = Sent::default();
        let mut held_back: HashSet<String> = HashSet::new();
        for entry in entries {
            let lane = lane(&entry);
            if entry.refused || lane.as_ref().is_some_and(|l| held_back.contains(l)) {
                continue;
            }
            let Some(outcome) = self.send_entry(&sender, &entry).await? else {
                continue;
            };
            if outcome.holds_back()
                && let Some(lane) = lane
            {
                held_back.insert(lane);
            }
            self.record(&account.actor, &entry, outcome, &mut sent)
                .await?;
        }
        Ok(sent)
    }

    /// Whether every file `change` carries is uploaded, so it can go. An
    /// edit's cover counts only when the message it edits is an article.
    async fn ready(
        &self,
        sender: &Sender<'_>,
        place: &SocialPlace,
        change: &SocialChange,
    ) -> SocialResult<Result<(), NotReady>> {
        Ok(match change {
            SocialChange::Post(post) => {
                content::ready(&post.content, post.kind == ContentKind::Article)
            }
            SocialChange::Edit { message, content } => {
                content::ready(content, sender.is_article(place, message).await?)
            }
            _ => Ok(()),
        })
    }

    /// Send one queued change, its files uploaded first; `None` when it
    /// was taken back meanwhile.
    async fn send_entry(
        &self,
        sender: &Sender<'_>,
        entry: &SocialOutboxEntry,
    ) -> SocialResult<Option<Outcome>> {
        if unsent_here(&entry.change) {
            return Ok(Some(Outcome::NotSentHere));
        }
        if let SocialChange::Profile(_) = entry.change {
            return self.send_profile(sender, entry).await;
        }
        let (place, target) = match self.place_of(sender, entry).await? {
            Ok(found) => found,
            Err(outcome) => return Ok(Some(outcome)),
        };
        // Uploaded before the account is held: an upload can take long,
        // and signing out or in again need not wait for it.
        let change = match self
            .upload_files(sender, entry.clone(), Some(&place), Some(&target))
            .await?
        {
            Uploaded::Ready(change) => *change,
            Uploaded::TakenBack => return Ok(None),
            Uploaded::Not(outcome) => return Ok(Some(outcome)),
        };
        // Held for each change, so signing out or in again waits for the
        // one being sent, but never for the whole pass.
        let _account = self.hold(sender.actor()).await;
        let (place, target) = match self.place_of(sender, entry).await? {
            Ok(found) => found,
            Err(outcome) => return Ok(Some(outcome)),
        };
        // Checked before it is marked tried: one that waits for its files
        // may still be taken back.
        if let Err(not_ready) = self.ready(sender, &place, &change).await? {
            return Ok(Some(not_ready.into()));
        }
        let (account, client_id) = (entry.account.clone(), entry.client_id.clone());
        let tried = self
            .blocking(move |store| store.social_change_tried(&account, &client_id))
            .await?;
        if tried.is_none() {
            return Ok(None);
        }
        let going = Going {
            client_id: &entry.client_id,
            attempts: entry.attempts,
            place: &place,
            target: &target,
        };
        let sent = match &change {
            SocialChange::Post(post) => sender.post(&going, post).await,
            SocialChange::Edit { message, content } => sender.edit(&going, message, content).await,
            SocialChange::Delete { message } => sender.delete(&going, message).await,
            SocialChange::React { message, key, on } => {
                sender.react(&going, message, key, *on).await
            }
            SocialChange::Read { message } => sender.read(&going, message).await,
            SocialChange::Follow { on, .. } => sender.follow(&going, *on).await,
            // Sent above, by `send_profile`, or not sent here at all.
            SocialChange::Profile(_)
            | SocialChange::ChannelNotices { .. }
            | SocialChange::GroupNotices { .. } => Ok(Outcome::NotSentHere),
        };
        settled(sent).map(Some)
    }

    /// The place `entry` goes to, and where that is; what comes of it
    /// when it cannot go there.
    async fn place_of(
        &self,
        sender: &Sender<'_>,
        entry: &SocialOutboxEntry,
    ) -> SocialResult<Result<(SocialPlace, Target), Outcome>> {
        let Some(place_id) = entry.place.clone() else {
            return Ok(Err(Outcome::Refused(
                "This change names no place, so it cannot be sent.".into(),
            )));
        };
        let account = entry.account.clone();
        let place = self
            .blocking(move |store| store.social_place(&account, &place_id))
            .await?;
        let Some(place) = place else {
            return Ok(Err(Outcome::Refused(
                "Its place is no longer here; it may have been left.".into(),
            )));
        };
        let Some(target) = Target::of(&place, sender.actor()) else {
            tracing::warn!(place = %place.id, "a change names a place nothing can be sent to");
            let why = "Nothing can be sent to this place.".to_owned();
            return Ok(Err(Outcome::Refused(why)));
        };
        Ok(Ok((place, target)))
    }

    /// Keep what came of `entry`, count it, and say so.
    ///
    /// A post leaves the outbox as its copy is kept, by whichever write
    /// keeps it first (the answer, a socket, a sync or a backfill), and
    /// that write tells it sent ([`crate::live::apply::sent`]). Its copy
    /// may arrive while its own answer is lost, so a failure is not kept
    /// for a post no longer queued: it is sent, and was told so. Any other
    /// change no longer queued was given up.
    async fn record(
        &self,
        account: &str,
        entry: &SocialOutboxEntry,
        outcome: Outcome,
        sent: &mut Sent,
    ) -> SocialResult<()> {
        let (name, client_id) = (account.to_owned(), entry.client_id.clone());
        let gone = if matches!(entry.change, SocialChange::Post(_)) {
            Recorded::SentAlready
        } else {
            Recorded::Nothing
        };
        let recorded = match outcome {
            Outcome::Done => {
                let removed = self
                    .blocking(move |store| store.remove_social_change(&name, &client_id))
                    .await?;
                if removed { Recorded::Sent } else { gone }
            }
            Outcome::Again { error, retry_after } => {
                let why = error.clone();
                let kept = self
                    .blocking(move |store| store.social_change_failed(&name, &client_id, &why))
                    .await?;
                if kept.is_none() {
                    gone
                } else {
                    sent.retry_after = sent.retry_after.max(retry_after);
                    tracing::info!(%account, client_id = %entry.client_id, %error, "a change failed; it is tried again");
                    Recorded::NotSent {
                        error,
                        refused: false,
                    }
                }
            }
            Outcome::NotUploaded { error, retry_after } => {
                let why = error.clone();
                let kept = self
                    .blocking(move |store| {
                        store.social_change_not_uploaded(&name, &client_id, &why)
                    })
                    .await?;
                if kept.is_none() {
                    Recorded::Nothing
                } else {
                    sent.retry_after = sent.retry_after.max(retry_after);
                    tracing::info!(%account, client_id = %entry.client_id, %error, "a file could not be uploaded; it is tried again");
                    Recorded::NotSent {
                        error,
                        refused: false,
                    }
                }
            }
            Outcome::Refused(error) => {
                let why = error.clone();
                let kept = self
                    .blocking(move |store| store.social_change_refused(&name, &client_id, &why))
                    .await?;
                if kept.is_none() {
                    gone
                } else {
                    tracing::warn!(%account, client_id = %entry.client_id, %error, "a change was refused");
                    Recorded::NotSent {
                        error,
                        refused: true,
                    }
                }
            }
            Outcome::Waiting => {
                sent.waiting += 1;
                Recorded::Nothing
            }
            Outcome::NotSentHere => Recorded::Nothing,
        };
        let (account, client_id, place) = (
            account.to_owned(),
            entry.client_id.clone(),
            entry.place.clone(),
        );
        match recorded {
            Recorded::Sent => {
                sent.sent += 1;
                self.live.tell(LiveEvent::Sent {
                    account,
                    client_id,
                    place,
                });
            }
            Recorded::SentAlready => sent.sent += 1,
            Recorded::NotSent { error, refused } => {
                if refused {
                    sent.refused += 1;
                } else {
                    sent.failed += 1;
                }
                self.live.tell(LiveEvent::NotSent {
                    account,
                    client_id,
                    place,
                    error,
                    refused,
                });
            }
            Recorded::Nothing => {}
        }
        Ok(())
    }
}

/// What a pass says of a change once its outcome is kept.
enum Recorded {
    /// It reached its provider.
    Sent,
    /// It reached its provider, and keeping its copy said so.
    SentAlready,
    /// It did not, and why; `refused` when it never will.
    NotSent { error: String, refused: bool },
    /// Nothing to say: it waits, is another engine's, or was given up.
    Nothing,
}

/// Whether `change` is one of the features another engine sends (notices
/// settings): it is left queued for it.
fn unsent_here(change: &SocialChange) -> bool {
    matches!(
        change,
        SocialChange::ChannelNotices { .. } | SocialChange::GroupNotices { .. }
    )
}
