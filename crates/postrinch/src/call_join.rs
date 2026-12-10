//! Joining a call and staying in it: what fills the window's
//! [`CallUi`] from the engine and the devices.
//!
//! - **Joining** (`join`): Join or Start call on the getting-ready screen
//!   joins the place's call at its host (`Social::join_call`, which starts
//!   one in a quiet channel, or rings the other person of a private
//!   conversation), muted if the microphone is off or there is none, and
//!   starts its media with the microphone the screen opened. A camera the
//!   person wanted on is then turned on through the media, which says why
//!   if it can't be ([`postrinch_calls::Notice`]).
//! - **In the call**: each change of the media's view is copied into the
//!   [`CallUi`], with who spoke last, one's own camera's preview, and the
//!   place followed when a moderator moves one to another channel.
//! - **The end**: when the line ends, the call is let go and its place
//!   says how it ended (`call_words::ended`). Leaving lets it go at once.
//!   A line lost for good while the call may well go on is kept on the
//!   screen to join again instead (`call_rejoin.rs`).
//!
//! The joined call lives on the window's thread, here, not in a signal: a
//! [`CallMedia`] is neither `Clone` nor `Send`, and dropping it leaves the
//! call.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use postrinch_calls::{Camera, CameraState, Line, MediaTrack, MicrophoneState, Screen};
use postrinch_social::{CallEnd, JoinOptions};
use postrinch_store::PlaceRef;
use rinch::prelude::*;

use crate::call_line::{Bring, InCall, Joined, Left};
use crate::call_ready::Joining;
use crate::call_stage::{Seen, Video, track_id};
use crate::call_ui::{CallUi, Live, Origin, channel_beside, channel_id};
use crate::state::State;

/// The call one is in.
pub(crate) struct Session {
    /// The join it came of ([`Live::join`]).
    pub join: u64,
    pub media: Rc<dyn InCall>,
    /// One's own camera while it is on, for its preview.
    pub camera: RefCell<Option<Camera>>,
    /// Whether one had a microphone in the call (open or opening), as
    /// last seen while the line was not over: the media lets it go when
    /// the call ends, and joining again opens the one chosen anew.
    pub microphone: Cell<bool>,
    /// The last ask to turn the camera on or off, counted: a camera that
    /// finishes opening after a later ask is let go, not turned on.
    pub camera_asks: Cell<u64>,
    /// One's screen while it is shared, to show it on the stage.
    pub screen: RefCell<Option<Screen>>,
    /// The last ask to share or stop sharing, counted: a share picked
    /// after a later ask (Stop sharing while the picker was open) is let
    /// go, not shared.
    pub screen_asks: Cell<u64>,
}

thread_local! {
    static SESSION: RefCell<Option<Rc<Session>>> = const { RefCell::new(None) };
    /// The call's video tracks by id, for the tiles to show.
    static TRACKS: RefCell<HashMap<String, MediaTrack>> = RefCell::new(HashMap::new());
    /// The last join's id.
    static JOINS: Cell<u64> = const { Cell::new(0) };
}

/// How long quitting waits for the host to hear one left a call.
const QUIT_WAIT: Duration = Duration::from_secs(2);

/// The video track `id` of the call one is in, if it is still there.
pub fn track(id: &str) -> Option<MediaTrack> {
    TRACKS.with(|t| t.borrow().get(id).cloned())
}

/// The call one is in, if any.
pub(crate) fn session() -> Option<Rc<Session>> {
    SESSION.with(|s| s.borrow().clone())
}

/// Take the call one is in from the window, with its videos: it is let
/// go when what this gives is dropped.
pub(crate) fn take_session() -> Option<Rc<Session>> {
    TRACKS.with(|t| t.borrow_mut().clear());
    SESSION.with(|s| s.borrow_mut().take())
}

/// Run `work` on this thread for the call, not for the view it was asked
/// from: a task spawned from a view's handler is dropped when the view
/// goes, and joining or leaving takes the view away.
pub(crate) fn detached(work: impl std::future::Future<Output = ()> + 'static) {
    rinch::unowned(|| {
        spawn_local(work);
    });
}

/// Ask the engine whether `place` takes calls, once: its host hosts calls
/// of its kind. Left unknown if the engine can't tell now.
pub fn learn_takes(state: State, place: PlaceRef) {
    let ui = state.social.call;
    if ui.takes_calls(&place).is_some() {
        return;
    }
    let (account, id) = (place.account.clone(), place.id.clone());
    let asked = crate::social_accounts::on_engine(
        move |social| async move { social.call_place(&account, &id).await },
        move |answer| match crate::social_join::flat(answer) {
            Ok(call_place) => ui.takes.update(|t| {
                t.insert(place, call_place.takes_calls());
            }),
            Err(why) => tracing::info!("whether a place takes calls is not known: {why}"),
        },
    );
    if !asked {
        tracing::info!("whether a place takes calls is not known: the engine is not running");
    }
}

/// Join the call of `place` with what getting ready opened and chose.
pub fn join(state: State, place: PlaceRef, direct: bool, joining: Joining) {
    let ui = state.social.call;
    if ui.live.with(Option::is_some) {
        // One call at a time: the screen offers no Join while in one.
        return;
    }
    let join = next_join();
    ui.ready.set(None);
    ui.forget_ended(&place);
    ui.choice.set(joining.choice.clone());
    let from = Origin::of(state, &place, direct);
    ui.live.set(Some(Live {
        place: place.clone(),
        direct,
        since: None,
        join,
        from,
        lost: None,
    }));
    let Joining {
        microphone,
        camera,
        choice,
    } = joining;
    let options = JoinOptions {
        muted: Some(!choice.microphone_on || microphone.is_none()),
        camera: Some(false),
        ..JoinOptions::default()
    };
    let wanted_camera = camera.filter(|_| choice.camera_on);
    let asked = (ui.reach.get().join)(
        place,
        options,
        Box::new(move |answer| match answer {
            Ok(start) => {
                let bring = Bring {
                    microphone,
                    ..Bring::default()
                };
                joined(state, join, start, bring, wanted_camera);
            }
            Err(why) => not_joined(ui, join, why),
        }),
    );
    if !asked {
        not_joined(ui, join, crate::social_said::STOPPED.to_owned());
    }
}

/// A new join's id: an answer to any earlier one is not taken for it.
pub(crate) fn next_join() -> u64 {
    JOINS.with(|j| {
        j.set(j.get() + 1);
        j.get()
    })
}

/// Join `join` was refused: back to the place, which says why. Nothing
/// is cleared for a join since left or superseded, or once a call is
/// held.
fn not_joined(ui: CallUi, join: u64, why: String) {
    let Some(place) = joining(ui, join) else {
        return;
    };
    if session().is_some() {
        return;
    }
    ui.clear();
    ui.ended.update(|e| {
        e.insert(place, format!("The call wasn't joined: {why}"));
    });
}

/// The place of the call `join` is joining, while it is the window's.
pub(crate) fn joining(ui: CallUi, join: u64) -> Option<PlaceRef> {
    ui.live.with(|l| {
        l.as_ref()
            .filter(|l| l.join == join)
            .map(|l| l.place.clone())
    })
}

/// The host took join `join`: start its media. Left at once (`start`
/// dropped, and with it the participation) if the person left while it
/// was on its way, or joined again since.
pub(crate) fn joined(state: State, join: u64, start: Joined, bring: Bring, camera: Option<Camera>) {
    let ui = state.social.call;
    if joining(ui, join).is_none() || session().is_some() {
        return;
    }
    let media = match start(bring) {
        Ok(media) => media,
        Err(why) => return not_joined(ui, join, why),
    };
    let since = media.started_at();
    let session = Rc::new(Session {
        join,
        media,
        camera: RefCell::new(None),
        microphone: Cell::new(false),
        camera_asks: Cell::new(0),
        screen: RefCell::new(None),
        screen_asks: Cell::new(0),
    });
    SESSION.with(|s| *s.borrow_mut() = Some(session.clone()));
    ui.live.update(|l| {
        if let Some(l) = l {
            l.since = Some(since);
            l.lost = None;
        }
    });
    let weak = Rc::downgrade(&session);
    session.media.on_change(Box::new(move || {
        if let Some(session) = weak.upgrade() {
            changed(state, &session);
        }
    }));
    changed(state, &session);
    if let Some(camera) = camera {
        turn_camera_on(state, &session, camera);
    }
}

/// Turn one's camera on with `camera`, or switch to it, keeping it for
/// its preview while the media keeps it on.
pub(crate) fn turn_camera_on(state: State, session: &Session, camera: Camera) {
    session.media.set_camera(Some(camera.clone()));
    if session.media.view().me.camera != CameraState::Off {
        *session.camera.borrow_mut() = Some(camera);
    }
    changed(state, session);
}

/// Copy the call as it stands into the window.
pub(crate) fn changed(state: State, session: &Session) {
    let ui = state.social.call;
    let view = session.media.view();
    if let Line::Ended(end) = &view.line {
        let (end, join) = (end.clone(), session.join);
        // Let the call go once the media is done telling of it.
        detached(async move {
            if end.rejoinable() {
                crate::call_rejoin::lost(state, join, &end);
            } else {
                finish(state, join, Some(end));
            }
        });
        return;
    }
    let microphone = view.me.microphone != MicrophoneState::Missing;
    session.microphone.set(microphone);
    if view.me.camera == CameraState::Off {
        session.camera.borrow_mut().take();
    }
    if view.me.screen == CameraState::Off {
        session.screen.borrow_mut().take();
    }
    let (seen, mut tracks) = Seen::of(&view);
    let own = session.camera.borrow().as_ref().map(Camera::view);
    let own_video = own.and_then(|track| {
        let id = track_id(&track)?;
        tracks.push((id.clone(), track));
        Some(Video { id, mirrored: true })
    });
    let shared = session.screen.borrow().as_ref().map(Screen::view);
    let own_screen = shared.and_then(|track| {
        let id = track_id(&track)?;
        tracks.push((id.clone(), track));
        Some(Video {
            id,
            mirrored: false,
        })
    });
    TRACKS.with(|t| *t.borrow_mut() = tracks.into_iter().collect());
    let speaking = view
        .participants
        .iter()
        .find(|p| p.speaking)
        .map(|p| p.session.as_str().to_owned());
    ui.choices.update(|c| {
        if c.own_video != own_video {
            c.own_video = own_video;
        }
        if c.own_screen != own_screen {
            c.own_screen = own_screen;
        }
        if speaking.is_some() && c.last_spoke != speaking {
            c.last_spoke = speaking;
        }
    });
    follow(state, session.media.channel());
    ui.view.set(Some(seen));
}

/// Follow the call to the channel `to` a moderator moved one to (§9.6).
fn follow(state: State, to: Option<String>) {
    let ui = state.social.call;
    let Some(to) = to else {
        return;
    };
    let Some(from) = ui.live.with(|l| l.as_ref().map(|l| l.place.clone())) else {
        return;
    };
    if channel_id(&from.id) == Some(to.as_str()) {
        return;
    }
    let Some(id) = channel_beside(&from.id, to.as_str()) else {
        return;
    };
    let moved = PlaceRef {
        account: from.account.clone(),
        id,
    };
    // Named as its account knows it; one it doesn't know yet keeps the
    // name it had rather than show its id.
    let named = Origin::known(state, &moved, false);
    ui.live.update(|l| {
        if let Some(l) = l {
            l.place = moved.clone();
            // Still the view it was joined in, the channel now the one moved to.
            if let Some(named) = &named {
                l.from.name = named.name.clone();
                l.from.group = named.group.clone().or(l.from.group.take());
            }
        }
    });
    let shown = state.social.shown_place();
    let was_shown = shown.is_some_and(|p| crate::social_ui::is_place(&p, &from));
    let listed = state
        .social
        .open_places()
        .iter()
        .any(|p| crate::social_ui::is_place(p, &moved));
    if was_shown && listed {
        state.choose_social_tab(Some(moved));
    }
}

/// Leave the call one is in, or is joining. What it gives is done once
/// the host heard one leave a call one was in (or gave up waiting); the
/// leave goes on whether it is waited on or not.
pub(crate) fn leave(state: State) -> Option<Left> {
    let join = state
        .social
        .call
        .live
        .with(|l| l.as_ref().map(|l| l.join))?;
    let left = session().map(|session| session.media.leave());
    finish(state, join, None);
    left
}

/// Leave the call of `account`'s, or stop getting ready for one: the
/// account is going. `then` runs once the host heard one leave (at most
/// about two seconds, `CallMedia::leave`), or at once with no call of
/// its: the account's key must not be revoked before the leave is sent
/// with it.
pub(crate) fn account_going(state: State, account: &str, then: impl FnOnce() + 'static) {
    let ui = state.social.call;
    let ours = |place: &PlaceRef| place.account.eq_ignore_ascii_case(account);
    let mut left = None;
    if ui.live.with(|l| l.as_ref().is_some_and(|l| ours(&l.place))) {
        left = leave(state);
    }
    if ui.ready.with(|r| r.as_ref().is_some_and(ours)) {
        ui.cancel();
    }
    match left {
        Some(left) => detached(async move {
            left.await;
            then();
        }),
        None => then(),
    }
}

/// The app is quitting: leave the call one is in at the host first, so
/// the others see one leave rather than drop, waiting briefly.
pub fn leave_on_quit() {
    if let Some(session) = session() {
        session.media.leave_before_quitting(QUIT_WAIT);
    }
}

/// Let the call of `join` go, if it is still the window's: its place says
/// how it ended, if it says anything.
pub(crate) fn finish(state: State, join: u64, end: Option<CallEnd>) {
    let ui = state.social.call;
    let Some(place) = joining(ui, join) else {
        return;
    };
    let gone = take_session();
    crate::call_rejoin::forget();
    ui.clear();
    let said = end.and_then(|end| crate::call_words::ended(&end, &crate::dates::now()));
    if let Some(said) = said {
        ui.ended.update(|e| {
            e.insert(place, said);
        });
    }
    // Dropped last, with the window's call already let go.
    drop(gone);
}

#[cfg(test)]
#[path = "call_join_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "call_rejoin_tests.rs"]
mod rejoin_tests;

#[cfg(test)]
#[path = "call_audio_tests.rs"]
mod audio_tests;

#[cfg(test)]
#[path = "call_share_tests.rs"]
mod share_tests;
