//! A call whose connection was lost for good, after the calls mockup's
//! "Couldn't rejoin" (`design/mockups/ofscp-calls.html`).
//!
//! While the line is only down the media keeps the call, and with it the
//! microphone and camera, and comes back on its own, for a minute
//! (`Line::Down`; the screen fades the stage). The devices stay open
//! then because a resume may keep the call's connections (§9.3), whose
//! tracks go on sending from them as soon as the line is back; the
//! minute bounds it. Past that, or when the host says the call went on
//! without one, the call ends in a way that it may well still be going
//! ([`CallEnd::rejoinable`]): it is not joined again on its own, since a
//! fresh join can't tell that apart from being taken out, moved, or gone
//! on elsewhere. Instead the media is let go, and with it every device:
//! no microphone or camera stays open, light or indicator on, while
//! nothing is being sent. The screen keeps the call as it was last seen,
//! faded, saying why, with Rejoin:
//!
//! - **Rejoin** joins that same call again (`Social::rejoin_call`), muted
//!   and deafened as one was, or as one chose since (also while the
//!   rejoin is under way), and opens the microphone and camera chosen
//!   anew once in it, if one had them. A call over meanwhile lands on the
//!   channel, which says so; anything else says why again.
//! - **Leave**, where it always is, lands on the channel, with the call
//!   still on there and Join under it.

use std::cell::RefCell;

use postrinch_calls::{CameraState, MuteDeafen};
use postrinch_social::{CallEnd, JoinOptions, NotBack};

use crate::call_act::{Act, open_camera, open_microphone};
use crate::call_join::{Session, finish, joined, joining, next_join, session, take_session};
use crate::call_line::{Bring, Joined, NotRejoined};
use crate::call_ui::{CallUi, Lost};
use crate::state::State;

/// What a lost call is joined again with: no device, only what to open.
#[derive(Debug, Clone, PartialEq)]
struct Kept {
    /// The call's id at its host: only that call is joined again.
    call: String,
    /// Whether one had a microphone: the one chosen opens once joined.
    microphone: bool,
    /// Whether one's camera was on: the one chosen opens once joined.
    camera: bool,
    /// Muted and deafened as one was, or chose since.
    sound: MuteDeafen,
}

impl Kept {
    /// The join: muted, as no microphone is open yet (it opens once in
    /// the call, and one is heard then if one wants to be), and deafened
    /// as one is.
    fn options(&self) -> JoinOptions {
        JoinOptions {
            muted: Some(true),
            deafened: Some(self.sound.deafened()),
            camera: Some(false),
            ..JoinOptions::default()
        }
    }
}

thread_local! {
    static KEPT: RefCell<Option<Kept>> = const { RefCell::new(None) };
}

/// The call of join `join` ended as `end`, only because its connection
/// did: let its media and devices go, keeping what joining it again
/// needs, and show it faded with why.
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
        microphone: gone.microphone.get(),
        camera: gone.camera.borrow().is_some(),
        sound: MuteDeafen::new(me.muted, me.deafened, me.muted_before_deafening),
    };
    KEPT.with(|k| *k.borrow_mut() = Some(kept));
    ui.choices.update(|c| {
        c.own_video = None;
        c.own_screen = None;
    });
    ui.view.update(|v| {
        if let Some(v) = v {
            v.down = true;
            // Their videos went with the media: their pictures show.
            for other in &mut v.others {
                other.video = None;
                other.screen_video = None;
                other.speaking = false;
            }
            v.me.speaking = false;
            // A share is not kept: once back, one shares again.
            v.me.screen = CameraState::Off;
        }
    });
    set_lost(ui, join, Lost::Failed(crate::call_words::not_back(end)));
    // The media, and the camera and screen kept to show: every device,
    // and the share, goes.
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
                let bring = Bring {
                    microphone: None,
                    muted_before_deafening: Some(kept.sound.muted_before_deafening()),
                };
                joined(state, join, start, bring, None);
                if let Some(session) = session().filter(|s| s.join == join) {
                    as_kept(state, &session, &kept);
                }
            }
        }
        Err(NotRejoined::Over) => {
            finish(state, join, Some(CallEnd::NotBack(NotBack::CallEnded)));
        }
        Err(NotRejoined::Why(why)) => set_lost(ui, join, Lost::Failed(why)),
    }
}

/// In the call again, as joined: be muted and deafened as one chose
/// (the join said deafened as one was when Rejoin was pressed, and muted
/// for want of a microphone), and open the microphone and camera chosen,
/// as one had them. Unmuted, the host hears one once the microphone is
/// open (`CallMedia::use_microphone`).
fn as_kept(state: State, session: &Session, kept: &Kept) {
    let media = &session.media;
    let sound = kept.sound;
    if sound.deafened() {
        if !media.view().me.deafened {
            media.set_muted(sound.muted_before_deafening());
            media.set_deafened(true);
        }
    } else {
        // Back to the mute brought from before deafening, if deafened.
        media.set_deafened(false);
        if media.view().me.muted != sound.muted() {
            media.set_muted(sound.muted());
        }
    }
    let choice = state.social.call.choice.get();
    // Unmuting with no microphone opens the one chosen, as in the call.
    if kept.microphone || !sound.muted() {
        let said = "Your microphone can't be used";
        open_microphone(state, session, choice.microphone, said);
    }
    if kept.camera {
        open_camera(state, choice.camera);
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

/// Whether a lost call is kept to join again (for tests: it holds no
/// device either way).
#[cfg(test)]
pub(crate) fn kept() -> bool {
    KEPT.with(|k| k.borrow().is_some())
}

/// Do `what` to the lost call while it waits for Rejoin, or while a
/// rejoin is under way: one's microphone, sound and camera are what it is
/// joined again with. Only the choice is kept: no device opens until the
/// call is joined. `false` for anything else, or with no lost call.
pub(crate) fn kept_act(state: State, what: &Act) -> bool {
    let ui = state.social.call;
    let out = ui
        .live
        .with(|l| l.as_ref().is_some_and(|l| l.lost.is_some()));
    if !out || KEPT.with(|k| k.borrow().is_none()) {
        return false;
    }
    match what {
        Act::Mute(muted) => keep(ui, |k| k.sound.set_muted(*muted)),
        Act::Deafen(deafened) => keep(ui, |k| k.sound.set_deafened(*deafened)),
        Act::Camera(on) => keep(ui, |k| k.camera = *on),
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
        Some((k.sound, k.camera))
    });
    let Some((sound, camera)) = shown else {
        return;
    };
    ui.view.update(|v| {
        if let Some(v) = v {
            v.me.muted = sound.muted();
            v.me.deafened = sound.deafened();
            v.me.camera = if camera {
                CameraState::On
            } else {
                CameraState::Off
            };
        }
    });
}
