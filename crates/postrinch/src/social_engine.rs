//! The OFSCP engine running with the window (docs/ofscp.md, "Crates":
//! `Social::keep_connected` on sync's thread and runtime): every social
//! account that can be is kept live, and what the engine tells
//! ([`LiveEvent`]) reloads what the window shows, Social, the rail's
//! badge and notices included, as it happens rather than on a timer.
//!
//! Events come in bursts (a catch-up keeps hundreds of messages), so the
//! window is told at once of the first and then at most once per
//! [`SETTLE`] while more come.

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;
use std::time::Duration;

use postrinch_ofscp::{Options, Tls, Transport};
use postrinch_social::{DraftFileUpload, Keychain, LiveEvent, Social};
use postrinch_store::Store;
use rinch::prelude::*;
use tokio::runtime::Handle;
use tokio::sync::broadcast::{self, error::RecvError};

use crate::social_media_sent::note_media;
use crate::social_people::{People, note_people};
use crate::social_upload_heard::note_upload;

/// The least time between two tellings of the window.
const SETTLE: Duration = Duration::from_millis(300);

/// What the engine's events change in the window: signals it bumps or
/// sets from sync's threads (with `send`).
#[derive(Clone, Copy)]
pub struct SocialLive {
    /// Social mode, the rail's badge and notices reload on it.
    pub changed: Signal<u64>,
    /// Settings' social accounts reload on it: their state and profile.
    pub accounts: Signal<u64>,
    /// The providers each account's sessions are signed in to, by actor
    /// lower-cased.
    pub connected: Signal<HashMap<String, BTreeSet<String>>>,
    /// The composers' drafts' files on their way up.
    pub uploads: Signal<Vec<DraftFileUpload>>,
    /// How far the files of messages being sent are up: bytes sent of all,
    /// by [`crate::social_media::Media::key`].
    pub sending: Signal<HashMap<String, (u64, u64)>>,
    /// What is known of people: their names and presence.
    pub people: Signal<People>,
}

/// What an event asks of the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Told {
    /// What Social shows changed.
    pub social: bool,
    /// An account's state or profile changed.
    pub accounts: bool,
}

impl Told {
    fn and(self, other: Told) -> Told {
        Told {
            social: self.social || other.social,
            accounts: self.accounts || other.accounts,
        }
    }

    fn any(self) -> bool {
        self.social || self.accounts
    }
}

/// The engine over `store`, trusting the system's certificates, with its
/// device keys in the keychain.
pub fn engine(store: Store) -> Result<Social, String> {
    let tls = Tls::platform().map_err(|e| format!("TLS: {e}"))?;
    let transport = Transport::new(tls, Options::default()).map_err(|e| e.to_string())?;
    Ok(Social::new(store, transport, Arc::new(Keychain::OFSCP)))
}

/// Keep every account that can be live, on `runtime`, telling the window
/// through `live` what changes.
pub fn run(social: &Social, runtime: &Handle, live: SocialLive) {
    // Subscribed before anything connects, so nothing told is missed.
    let events = social.live_events();
    let engine = social.clone();
    runtime.spawn(listen(
        events,
        move |event| {
            note_upload(live.uploads, event, &engine);
            note_media(live.sending, event);
            note_people(live.people, event, &engine);
            match event {
                Some(event) => note_session(live, event),
                None => note_sessions(live, &engine),
            }
        },
        move |told| tell(live, told),
    ));
    let social = social.clone();
    runtime.spawn(async move {
        if let Err(error) = social.keep_connected().await {
            tracing::warn!(%error, "social accounts are not kept connected");
        }
    });
}

/// Tell the engine `actor`'s outbox has something new, so it sends it now
/// rather than at the next connect. Nothing when the engine is not
/// running: the change waits in the outbox.
pub fn nudge_outbox(actor: &str) {
    if let Some(engine) = crate::actions::engine() {
        engine.social.outbox_changed(actor);
    }
}

/// Hand each of `events` to `seen` (`None` when some were missed), and
/// tell the window by `tell` what they change: the first of a burst at
/// once, the rest every [`SETTLE`].
/// Ends when the engine is gone.
pub(crate) async fn listen(
    mut events: broadcast::Receiver<LiveEvent>,
    seen: impl Fn(Option<&LiveEvent>),
    tell: impl Fn(Told),
) {
    loop {
        let first = match next(&mut events, &seen).await {
            Some(told) => told,
            None => return,
        };
        if !first.any() {
            continue;
        }
        tell(first);
        // Told again at a fixed time, not once events stop: a busy channel
        // or someone typing never goes quiet.
        let mut due = tokio::time::Instant::now() + SETTLE;
        let mut rest = Told::default();
        loop {
            match tokio::time::timeout_at(due, next(&mut events, &seen)).await {
                Ok(Some(told)) => rest = rest.and(told),
                Ok(None) => {
                    if rest.any() {
                        tell(rest);
                    }
                    return;
                }
                Err(_due) if rest.any() => {
                    tell(std::mem::take(&mut rest));
                    due = tokio::time::Instant::now() + SETTLE;
                }
                Err(_due) => break,
            }
        }
    }
}

/// The next event, as what it asks of the window; `None` once the engine
/// is gone. Events missed because the window fell behind count as
/// everything changed.
async fn next(
    events: &mut broadcast::Receiver<LiveEvent>,
    seen: &impl Fn(Option<&LiveEvent>),
) -> Option<Told> {
    match events.recv().await {
        Ok(event) => {
            seen(Some(&event));
            Some(told_by(&event))
        }
        Err(RecvError::Lagged(missed)) => {
            tracing::debug!(missed, "social events missed; reloading");
            seen(None);
            Some(Told {
                social: true,
                accounts: true,
            })
        }
        Err(RecvError::Closed) => None,
    }
}

fn tell(live: SocialLive, told: Told) {
    if told.social {
        live.changed.update_send(|n| *n += 1);
    }
    if told.accounts {
        live.accounts.update_send(|n| *n += 1);
    }
}

/// Read anew which providers each account is connected to: what says so
/// may be among the events missed.
fn note_sessions(live: SocialLive, social: &Social) {
    match social.store().social_accounts() {
        Ok(accounts) => {
            let connected = accounts
                .into_iter()
                .map(|account| {
                    let providers = social
                        .sessions(&account.actor)
                        .into_iter()
                        .filter(|session| session.connected)
                        .map(|session| session.provider)
                        .collect();
                    (account.actor.to_ascii_lowercase(), providers)
                })
                .collect();
            live.connected.update_send(move |c| *c = connected);
        }
        Err(error) => tracing::warn!(%error, "the social accounts could not be read"),
    }
}

/// Keep which providers an account is connected to.
fn note_session(live: SocialLive, event: &LiveEvent) {
    match event {
        LiveEvent::Connected { account, provider } => {
            let (account, provider) = (account.to_ascii_lowercase(), provider.clone());
            live.connected.update_send(move |c| {
                c.entry(account).or_default().insert(provider);
            });
        }
        LiveEvent::Disconnected {
            account, provider, ..
        } => {
            let (account, provider) = (account.to_ascii_lowercase(), provider.clone());
            live.connected.update_send(move |c| {
                if let Some(of) = c.get_mut(&account) {
                    of.remove(&provider);
                }
            });
        }
        _ => {}
    }
}

/// What `event` changes in the window.
pub fn told_by(event: &LiveEvent) -> Told {
    let social = Told {
        social: true,
        accounts: false,
    };
    match event {
        LiveEvent::CaughtUp { .. }
        | LiveEvent::Message { .. }
        | LiveEvent::Reactions { .. }
        | LiveEvent::Read { .. }
        | LiveEvent::Notification { .. }
        | LiveEvent::Place { .. }
        // No news, but the open stream may show it.
        | LiveEvent::Older { .. }
        | LiveEvent::NotSent { place: Some(_), .. }
        | LiveEvent::Sent { place: Some(_), .. } => social,
        // A change of no place: the profile, or a group's notices.
        LiveEvent::Groups { .. }
        | LiveEvent::Sent { place: None, .. }
        | LiveEvent::NotSent { place: None, .. }
        | LiveEvent::AccountState { .. } => Told {
            social: true,
            accounts: true,
        },
        LiveEvent::Connected { .. }
        | LiveEvent::Disconnected { .. }
        // People are kept apart (social_people.rs).
        | LiveEvent::Presence { .. }
        | LiveEvent::Person { .. }
        | LiveEvent::Typing { .. }
        // An upload's progress, and a draft's file's end, are the composer's
        // to show, not a reload.
        | LiveEvent::Uploading(_)
        | LiveEvent::DraftUpload(_)
        // A ring changes nothing kept: the window does not ring yet.
        | LiveEvent::Ringing { .. }
        | LiveEvent::RingEnded { .. } => Told::default(),
    }
}

#[cfg(test)]
#[path = "social_engine_tests.rs"]
mod tests;
