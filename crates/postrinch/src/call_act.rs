//! What the person does in the call one is in, from the call screen's
//! controls and tiles: one's own microphone, sound, camera and devices,
//! leaving, and a moderator's actions on others and the call (§9.5,
//! §9.6).
//!
//! The screen hands each as an [`Act`], so a test can see what it asks
//! for with no call behind it.

use std::rc::Rc;

use postrinch_calls::MicrophoneState;
use postrinch_social::Moderation;

use crate::call_join::{Session, detached, session, turn_camera_on};
use crate::state::State;

/// Something done in the call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Act {
    /// Mute oneself, or unmute.
    Mute(bool),
    /// Deafen oneself, or undeafen.
    Deafen(bool),
    /// Turn one's camera on, or off.
    Camera(bool),
    /// Share one's screen (the system's picker opens), or stop sharing.
    Share(bool),
    /// Be heard through this microphone (`None`: the system default).
    Microphone(Option<String>),
    /// Use this camera (`None`: the system default).
    CameraDevice(Option<String>),
    /// Play the call on this speaker (`None`: the system default).
    Speaker(Option<String>),
    /// List the devices plugged in, for a device menu just opened.
    ListDevices,
    /// Clear the notices shown.
    Dismiss,
    /// Leave the call.
    Leave,
    /// Join the call again, once one's line to it was lost.
    Rejoin,
    /// End the call for everyone (`call:end`).
    EndForEveryone,
    /// Do `what` to `user`, by address (`call:mute` and the rest).
    Moderate { user: String, what: Moderation },
}

/// What the screen hands its acts to.
pub type OnAct = Rc<dyn Fn(Act)>;

/// The window's [`OnAct`]: acts on the call one is in.
pub fn acting(state: State) -> OnAct {
    Rc::new(move |what| act(state, what))
}

/// Do `what` in the call one is in.
pub fn act(state: State, what: Act) {
    let ui = state.social.call;
    if crate::call_rejoin::kept_act(state, &what) {
        return;
    }
    match what {
        Act::Leave => drop(crate::call_join::leave(state)),
        Act::Rejoin => crate::call_rejoin::rejoin(state),
        Act::ListDevices => spawn_list(state),
        Act::EndForEveryone => end_for_everyone(state),
        Act::Moderate { user, what } => moderate(state, user, what),
        Act::Microphone(id) => {
            ui.choice.update(|c| c.microphone = id.clone());
            remember(state);
            with_session(|s| open_microphone(state, s, id, "That microphone can't be used"));
        }
        Act::CameraDevice(id) => {
            ui.choice.update(|c| c.camera = id.clone());
            remember(state);
            let on = session().is_some_and(|s| s.camera.borrow().is_some());
            if on {
                open_camera(state, id);
            }
        }
        Act::Speaker(id) => {
            ui.choice.update(|c| c.speaker = id.clone());
            remember(state);
            detached(async move {
                if let Err(problem) = postrinch_calls::set_speaker(id.as_deref()).await {
                    tracing::info!("the speaker was not chosen: {problem}");
                    ui.refused
                        .set(Some(format!("That speaker can't be used: {problem}")));
                }
            });
        }
        Act::Camera(true) => open_camera(state, ui.choice.with(|c| c.camera.clone())),
        Act::Camera(false) => with_session(|s| {
            next_camera_ask(s);
            s.camera.borrow_mut().take();
            s.media.set_camera(None);
        }),
        Act::Share(true) => crate::call_share::share(state),
        Act::Share(false) => with_session(crate::call_share::stop),
        Act::Mute(true) => with_session(|s| s.media.set_muted(true)),
        Act::Mute(false) => unmute(state),
        Act::Deafen(deafened) => with_session(|s| s.media.set_deafened(deafened)),
        Act::Dismiss => {
            ui.refused.set(None);
            with_session(|s| s.media.dismiss());
        }
    }
}

pub(crate) fn with_session(work: impl FnOnce(&Session)) {
    if let Some(session) = session() {
        work(&session);
    }
}

/// Keep the devices in use for the next call.
fn remember(state: State) {
    let choice = state.social.call.choice.get();
    crate::call_ready_devices::remember(state, &choice);
}

fn spawn_list(state: State) {
    detached(async move {
        let lists = postrinch_calls::list().await;
        state.social.call.devices.set(lists);
    });
}

/// Unmute. The media keeps what one asked for apart from the device:
/// unmuted with no microphone open, the host is still told muted, and the
/// one chosen opens; once it is open one is heard, if one has not muted
/// or deafened meanwhile. A microphone already opening is the one chosen
/// last (choosing one opens it), so it is not asked for again.
fn unmute(state: State) {
    with_session(|session| {
        session.media.set_muted(false);
        let missing = session.media.view().me.microphone == MicrophoneState::Missing;
        if missing {
            let id = state.social.call.choice.with(|c| c.microphone.clone());
            open_microphone(state, session, id, "No microphone");
        }
    });
}

/// Open the microphone `id` for the call of `session`, to be heard
/// through it once open. If it won't open, the screen says so, starting
/// with `said`, while the call is still the one one is in.
pub(crate) fn open_microphone(
    state: State,
    session: &Session,
    id: Option<String>,
    said: &'static str,
) {
    let opening = session.media.use_microphone(id);
    let join = session.join;
    detached(async move {
        if let Err(problem) = opening.await {
            tracing::info!("the microphone did not open: {problem}");
            if is_current(join) {
                let said = format!("{said}: {problem}");
                state.social.call.refused.set(Some(said));
            }
        }
    });
}

/// Whether the call of `join` is still the one one is in.
pub(crate) fn is_current(join: u64) -> bool {
    session().is_some_and(|s| s.join == join)
}

/// Open the camera `id` and turn it on, or switch to it, in the call one
/// is in. It is turned on only if, once open, that call is still the one
/// one is in and nothing has been asked of the camera since (turning it
/// off, or another camera); otherwise it is let go. With no call, nothing
/// opens.
pub(crate) fn open_camera(state: State, id: Option<String>) {
    let Some(asked_in) = session() else {
        return;
    };
    let (join, ask) = (asked_in.join, next_camera_ask(&asked_in));
    drop(asked_in);
    let opening = (state.social.call.reach.get().camera)(id);
    detached(async move {
        match opening.await {
            Ok(camera) => match session() {
                Some(s) if s.join == join && s.camera_asks.get() == ask => {
                    turn_camera_on(state, &s, camera);
                }
                _ => drop(camera),
            },
            Err(problem) => {
                tracing::info!("the camera did not open: {problem}");
                if is_current(join) {
                    let said = format!("Your camera can't be used: {problem}");
                    state.social.call.refused.set(Some(said));
                }
            }
        }
    });
}

/// Count a new ask of the camera, so an opening asked before it is let go.
fn next_camera_ask(session: &Session) -> u64 {
    let ask = session.camera_asks.get() + 1;
    session.camera_asks.set(ask);
    ask
}

/// The call's place, as the engine names it: its account and URI.
fn live_place(state: State) -> Option<(String, String)> {
    let live = state.social.call.live.get()?;
    Some((live.place.account, live.place.id))
}

fn end_for_everyone(state: State) {
    let Some((account, place)) = live_place(state) else {
        return;
    };
    let asked = crate::social_accounts::on_engine(
        move |social| async move { social.end_call(&account, &place).await },
        move |answer| refused(state, answer),
    );
    if !asked {
        stopped(state);
    }
}

fn moderate(state: State, user: String, what: Moderation) {
    let Some((account, place)) = live_place(state) else {
        return;
    };
    let asked = crate::social_accounts::on_engine(
        move |social| async move { social.moderate_call(&account, &place, &user, what).await },
        move |answer| refused(state, answer),
    );
    if !asked {
        stopped(state);
    }
}

/// The engine is not running: nothing reaches the host.
fn stopped(state: State) {
    let said = crate::social_said::STOPPED.to_owned();
    state.social.call.refused.set(Some(said));
}

/// Show why the host refused, if it did.
fn refused(state: State, answer: Result<postrinch_social::SocialResult<()>, String>) {
    if let Err(why) = crate::social_join::flat(answer) {
        state.social.call.refused.set(Some(why));
    }
}
