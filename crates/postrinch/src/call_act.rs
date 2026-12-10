//! What the person does in the call one is in, from the call screen's
//! controls and tiles: one's own microphone, sound, camera and devices,
//! leaving, and a moderator's actions on others and the call (§9.5,
//! §9.6).
//!
//! The screen hands each as an [`Act`], so a test can see what it asks
//! for with no call behind it.

use std::rc::Rc;

use postrinch_calls::{Camera, Microphone};
use postrinch_social::Moderation;

use crate::call_join::{Session, finish, session, turn_camera_on};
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
    match what {
        Act::Leave => {
            if let Some(session) = session() {
                session.media.leave();
            }
            finish(state, None);
        }
        Act::ListDevices => spawn_list(state),
        Act::EndForEveryone => end_for_everyone(state),
        Act::Moderate { user, what } => moderate(state, user, what),
        Act::Microphone(id) => {
            ui.choice.update(|c| c.microphone = id.clone());
            remember(state);
            with_session(move |_| switch_microphone(state, id));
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
            crate::call_join::detached(async move {
                if let Err(problem) = postrinch_calls::set_speaker(id.as_deref()).await {
                    tracing::info!("the speaker was not chosen: {problem}");
                    ui.refused
                        .set(Some(format!("That speaker can't be used: {problem}")));
                }
            });
        }
        Act::Camera(true) => open_camera(state, ui.choice.with(|c| c.camera.clone())),
        Act::Camera(false) => with_session(|s| {
            s.camera.borrow_mut().take();
            s.media.set_camera(None);
        }),
        Act::Mute(muted) => with_session(|s| s.media.set_muted(muted)),
        Act::Deafen(deafened) => with_session(|s| s.media.set_deafened(deafened)),
        Act::Dismiss => {
            ui.refused.set(None);
            with_session(|s| s.media.dismiss());
        }
    }
}

fn with_session(work: impl FnOnce(&Session)) {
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
    crate::call_join::detached(async move {
        let lists = postrinch_calls::list().await;
        state.social.call.devices.set(lists);
    });
}

/// Open the microphone `id` and be heard through it.
fn switch_microphone(state: State, id: Option<String>) {
    crate::call_join::detached(async move {
        match Microphone::open(id.as_deref()).await {
            Ok(microphone) => with_session(|s| s.media.switch_microphone(microphone)),
            Err(problem) => {
                tracing::info!("the microphone did not open: {problem}");
                let said = format!("That microphone can't be used: {problem}");
                state.social.call.refused.set(Some(said));
            }
        }
    });
}

/// Open the camera `id` and turn it on, or switch to it.
fn open_camera(state: State, id: Option<String>) {
    crate::call_join::detached(async move {
        match Camera::open(id.as_deref()).await {
            Ok(camera) => {
                if let Some(session) = session() {
                    turn_camera_on(state, &session, camera);
                }
            }
            Err(problem) => {
                tracing::info!("the camera did not open: {problem}");
                let said = format!("Your camera can't be used: {problem}");
                state.social.call.refused.set(Some(said));
            }
        }
    });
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
    crate::social_accounts::on_engine(
        move |social| async move { social.end_call(&account, &place).await },
        move |answer| refused(state, answer),
    );
}

fn moderate(state: State, user: String, what: Moderation) {
    let Some((account, place)) = live_place(state) else {
        return;
    };
    crate::social_accounts::on_engine(
        move |social| async move { social.moderate_call(&account, &place, &user, what).await },
        move |answer| refused(state, answer),
    );
}

/// Show why the host refused, if it did.
fn refused(state: State, answer: Result<postrinch_social::SocialResult<()>, String>) {
    if let Err(why) = crate::social_join::flat(answer) {
        state.social.call.refused.set(Some(why));
    }
}
