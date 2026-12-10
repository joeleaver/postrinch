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
//!
//! The joined call lives on the window's thread, here, not in a signal: a
//! [`CallMedia`] is neither `Clone` nor `Send`, and dropping it leaves the
//! call.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use postrinch_calls::{CallMedia, Camera, CameraState, Line, MediaTrack, Microphone};
use postrinch_ofscp::ofscp_core::wire::CallScope;
use postrinch_social::{CallEnd, CallEvents, CallHandle, JoinOptions};
use postrinch_store::PlaceRef;
use rinch::prelude::*;

use crate::call_ready::Joining;
use crate::call_stage::{Seen, Video, track_id};
use crate::call_ui::{CallUi, Live, channel_beside, channel_id};
use crate::state::State;

/// The call one is in.
pub(crate) struct Session {
    pub media: CallMedia,
    /// The participation, for the call's start and where it is.
    pub handle: CallHandle,
    /// One's own camera while it is on, for its preview.
    pub camera: RefCell<Option<Camera>>,
}

thread_local! {
    static SESSION: RefCell<Option<Rc<Session>>> = const { RefCell::new(None) };
    /// The call's video tracks by id, for the tiles to show.
    static TRACKS: RefCell<HashMap<String, MediaTrack>> = RefCell::new(HashMap::new());
}

/// The video track `id` of the call one is in, if it is still there.
pub fn track(id: &str) -> Option<MediaTrack> {
    TRACKS.with(|t| t.borrow().get(id).cloned())
}

/// The call one is in, if any.
pub(crate) fn session() -> Option<Rc<Session>> {
    SESSION.with(|s| s.borrow().clone())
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
    crate::social_accounts::on_engine(
        move |social| async move { social.call_place(&account, &id).await },
        move |answer| match crate::social_join::flat(answer) {
            Ok(call_place) => ui.takes.update(|t| {
                t.insert(place, call_place.takes_calls());
            }),
            Err(why) => tracing::info!("whether a place takes calls is not known: {why}"),
        },
    );
}

/// Join the call of `place` with what getting ready opened and chose.
pub fn join(state: State, place: PlaceRef, direct: bool, joining: Joining) {
    let ui = state.social.call;
    if ui.live.with(Option::is_some) {
        // One call at a time: the screen offers no Join while in one.
        return;
    }
    ui.ready.set(None);
    ui.forget_ended(&place);
    ui.choice.set(joining.choice.clone());
    ui.live.set(Some(Live {
        place: place.clone(),
        direct,
        since: None,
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
    let (account, id) = (place.account.clone(), place.id.clone());
    let (tx, rx) = tokio::sync::oneshot::channel();
    let asked = crate::social_accounts::on_engine(
        move |social| async move { social.join_call(&account, &id, options).await },
        move |answer| {
            let _ = tx.send(answer);
        },
    );
    if !asked {
        not_joined(ui, &place, crate::social_said::STOPPED.to_owned());
        return;
    }
    let wanted_camera = camera.filter(|_| choice.camera_on);
    detached(async move {
        let Ok(answer) = rx.await else {
            not_joined(ui, &place, crate::social_said::STOPPED.to_owned());
            return;
        };
        match crate::social_join::flat(answer) {
            Ok((handle, events)) => joined(state, place, handle, events, microphone, wanted_camera),
            Err(why) => not_joined(ui, &place, why),
        }
    });
}

/// The join was refused: back to the place, which says why.
fn not_joined(ui: CallUi, place: &PlaceRef, why: String) {
    if !is_live(ui, place) {
        return;
    }
    ui.clear();
    ui.ended.update(|e| {
        e.insert(place.clone(), format!("The call wasn't joined: {why}"));
    });
}

fn is_live(ui: CallUi, place: &PlaceRef) -> bool {
    ui.live
        .with(|l| l.as_ref().is_some_and(|l| &l.place == place))
}

/// The host took the join: start its media. Left at once (the handle
/// dropped) if the person left while it was on its way.
fn joined(
    state: State,
    place: PlaceRef,
    handle: CallHandle,
    events: CallEvents,
    microphone: Option<Microphone>,
    camera: Option<Camera>,
) {
    let ui = state.social.call;
    if !is_live(ui, &place) {
        return;
    }
    let Some(engine) = crate::actions::engine() else {
        return not_joined(ui, &place, crate::social_said::STOPPED.to_owned());
    };
    let since = handle.call().started_at;
    let Some(media) = CallMedia::start(handle.clone(), events, &engine.runtime, microphone, None)
    else {
        return not_joined(ui, &place, "the call was over before it was joined.".into());
    };
    let session = Rc::new(Session {
        media,
        handle,
        camera: RefCell::new(None),
    });
    SESSION.with(|s| *s.borrow_mut() = Some(session.clone()));
    ui.live.update(|l| {
        if let Some(l) = l {
            l.since = Some(since);
        }
    });
    let weak = Rc::downgrade(&session);
    session.media.on_change(move || {
        if let Some(session) = weak.upgrade() {
            changed(state, &session);
        }
    });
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
        let end = end.clone();
        // Let the call go once the media is done telling of it.
        detached(async move { finish(state, Some(end)) });
        return;
    }
    if view.me.camera == CameraState::Off {
        session.camera.borrow_mut().take();
    }
    let (seen, mut tracks) = Seen::of(&view);
    let own = session.camera.borrow().as_ref().map(Camera::view);
    let own_video = own.and_then(|track| {
        let id = track_id(&track)?;
        tracks.push((id.clone(), track));
        Some(Video { id, mirrored: true })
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
        if speaking.is_some() && c.last_spoke != speaking {
            c.last_spoke = speaking;
        }
    });
    follow(state, &session.handle);
    ui.view.set(Some(seen));
}

/// Follow the call to the channel a moderator moved one to (§9.6).
fn follow(state: State, handle: &CallHandle) {
    let ui = state.social.call;
    let CallScope::Channel { channel_id: to, .. } = handle.call().scope else {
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
    ui.live.update(|l| {
        if let Some(l) = l {
            l.place = moved.clone();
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

/// Let the call go: its place says how it ended, if it says anything.
pub(crate) fn finish(state: State, end: Option<CallEnd>) {
    let ui = state.social.call;
    let gone = SESSION.with(|s| s.borrow_mut().take());
    TRACKS.with(|t| t.borrow_mut().clear());
    let place = ui.live.with(|l| l.as_ref().map(|l| l.place.clone()));
    ui.clear();
    let said = end.and_then(|end| crate::call_words::ended(&end, &crate::dates::now()));
    if let (Some(place), Some(said)) = (place, said) {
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
