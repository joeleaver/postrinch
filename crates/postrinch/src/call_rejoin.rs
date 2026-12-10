//! A call whose connection was lost for good, after the calls mockup's
//! "Couldn't rejoin" (`design/mockups/ofscp-calls.html`).
//!
//! While the line is only down the media keeps the call and comes back on
//! its own, for a minute (`Line::Down`; the screen fades the stage). Past
//! that, or when the host says the call went on without one, the call
//! ends in a way that it may well still be going
//! ([`CallEnd::rejoinable`]): it is not joined again on its own, since a
//! fresh join can't tell that apart from being taken out, moved, or gone
//! on elsewhere. Instead the screen keeps the call as it was last seen,
//! faded, saying why, with Rejoin:
//!
//! - **Rejoin** joins that same call again (`Social::rejoin_call`) with
//!   the same microphone, kept open, and camera, muted and deafened as
//!   one was, or as one chose since. A call over meanwhile lands on the
//!   channel, which says so; anything else says why again.
//! - **Leave**, where it always is, lets it all go and lands on the
//!   channel, with the call still on there and Join under it.

use std::cell::RefCell;

use postrinch_calls::{Camera, CameraState, Microphone};
use postrinch_social::{CallEnd, JoinOptions, NotBack};

use crate::call_act::Act;
use crate::call_join::{detached, finish, joined, joining, next_join, session, take_session};
use crate::call_line::{Joined, NotRejoined};
use crate::call_ui::{CallUi, Lost};
use crate::state::State;

/// What a lost call is joined again with.
struct Kept {
    /// The call's id at its host: only that call is joined again.
    call: String,
    microphone: Option<Microphone>,
    camera: Option<Camera>,
    muted: bool,
    deafened: bool,
}

impl Kept {
    fn options(&self) -> JoinOptions {
        JoinOptions {
            muted: Some(self.muted || self.microphone.is_none()),
            deafened: Some(self.deafened),
            camera: Some(false),
            ..JoinOptions::default()
        }
    }
}

thread_local! {
    static KEPT: RefCell<Option<Kept>> = const { RefCell::new(None) };
}

/// The call of join `join` ended as `end`, only because its connection
/// did: let its media go, keeping what joining it again needs, and show
/// it faded with why.
pub(crate) fn lost(state: State, join: u64, end: &CallEnd) {
    let ui = state.social.call;
    if joining(ui, join).is_none() || session().is_none_or(|s| s.join != join) {
        return;
    }
    let Some(gone) = take_session() else {
        return;
    };
    let me = gone.media.view().me;
    let kept = Kept {
        call: gone.media.call_id(),
        microphone: gone.media.take_microphone(),
        camera: gone.camera.borrow_mut().take(),
        muted: me.muted,
        deafened: me.deafened,
    };
    KEPT.with(|k| *k.borrow_mut() = Some(kept));
    ui.choices.update(|c| c.own_video = None);
    ui.view.update(|v| {
        if let Some(v) = v {
            v.down = true;
            // Their videos went with the media: their pictures show.
            for other in &mut v.others {
                other.video = None;
                other.speaking = false;
            }
            v.me.speaking = false;
        }
    });
    set_lost(ui, join, Lost::Failed(crate::call_words::not_back(end)));
    drop(gone);
}

/// Rejoin: join the lost call again with what was kept.
pub(crate) fn rejoin(state: State) {
    let ui = state.social.call;
    let failed = ui.live.with(|l| {
        l.as_ref()
            .filter(|l| matches!(l.lost, Some(Lost::Failed(_))))
            .map(|l| l.place.clone())
    });
    let Some(place) = failed else {
        return;
    };
    let Some((call, options)) =
        KEPT.with(|k| (k.borrow().as_ref()).map(|k| (k.call.clone(), k.options())))
    else {
        return;
    };
    let join = next_join();
    ui.live.update(|l| {
        if let Some(l) = l {
            l.join = join;
            l.lost = Some(Lost::Rejoining);
        }
    });
    ui.refused.set(None);
    let asked = (ui.reach.get().rejoin)(
        place,
        call,
        options,
        Box::new(move |answer| answered(state, join, answer)),
    );
    if !asked {
        let why = crate::social_said::STOPPED.to_owned();
        set_lost(ui, join, Lost::Failed(why));
    }
}

/// The host's answer to rejoin `join`. Nothing is done for a rejoin
/// since left: a yes is dropped, and with it the participation.
fn answered(state: State, join: u64, answer: Result<Joined, NotRejoined>) {
    let ui = state.social.call;
    if joining(ui, join).is_none() {
        return;
    }
    match answer {
        Ok(start) => {
            if let Some(kept) = KEPT.with(|k| k.borrow_mut().take()) {
                joined(state, join, start, kept.microphone, kept.camera);
            }
        }
        Err(NotRejoined::Over) => {
            finish(state, join, Some(CallEnd::NotBack(NotBack::CallEnded)));
        }
        Err(NotRejoined::Why(why)) => set_lost(ui, join, Lost::Failed(why)),
    }
}

/// Say `lost` of the call of `join`, while it is the window's.
fn set_lost(ui: CallUi, join: u64, lost: Lost) {
    ui.live.update(|l| {
        if let Some(l) = l.as_mut().filter(|l| l.join == join) {
            l.lost = Some(lost);
        }
    });
}

/// Forget the lost call: left, or joined again.
pub(crate) fn forget() {
    KEPT.with(|k| k.borrow_mut().take());
}

/// Do `what` to the lost call while it waits for Rejoin: one's
/// microphone, sound and camera are what it is joined again with. `false`
/// for anything else, or with no lost call waiting.
pub(crate) fn kept_act(state: State, what: &Act) -> bool {
    let ui = state.social.call;
    let waiting = ui.live.with(|l| {
        l.as_ref()
            .is_some_and(|l| matches!(l.lost, Some(Lost::Failed(_))))
    });
    if !waiting || KEPT.with(|k| k.borrow().is_none()) {
        return false;
    }
    match what {
        Act::Mute(muted) => keep(ui, |k| {
            k.muted = *muted;
            // Unmuting while deafened undeafens, as in the call.
            k.deafened &= *muted;
        }),
        Act::Deafen(deafened) => keep(ui, |k| {
            k.deafened = *deafened;
            k.muted |= *deafened;
        }),
        Act::Camera(false) => keep(ui, |k| k.camera = None),
        Act::Camera(true) => {
            let id = ui.choice.with(|c| c.camera.clone());
            detached(async move {
                match Camera::open(id.as_deref()).await {
                    Ok(camera) => keep(ui, |k| k.camera = Some(camera)),
                    Err(problem) => {
                        tracing::info!("the camera did not open: {problem}");
                        let said = format!("Your camera can't be used: {problem}");
                        ui.refused.set(Some(said));
                    }
                }
            });
        }
        _ => return false,
    }
    true
}

/// Change what was kept, and show it on the faded stage.
fn keep(ui: CallUi, change: impl FnOnce(&mut Kept)) {
    let shown = KEPT.with(|k| {
        let mut k = k.borrow_mut();
        let k = k.as_mut()?;
        change(k);
        Some((k.muted, k.deafened, k.camera.is_some()))
    });
    let Some((muted, deafened, camera)) = shown else {
        return;
    };
    ui.view.update(|v| {
        if let Some(v) = v {
            v.me.muted = muted;
            v.me.deafened = deafened;
            v.me.camera = if camera {
                CameraState::On
            } else {
                CameraState::Off
            };
        }
    });
}
