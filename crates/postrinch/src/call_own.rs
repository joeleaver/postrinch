//! One's own microphone, sound, camera and screen share in the call, as the call
//! screen's controls (`ui::call_controls`) and the sidebar's call card
//! (`ui::call_card`) both show them: read from the engine's view of
//! oneself ([`postrinch_calls::SelfView`]), never kept apart, so the two
//! never disagree.

use postrinch_calls::{CameraState, MicrophoneState, SelfView};
use rinch::prelude::*;

use crate::call_ui::CallUi;

/// What one's own controls show.
#[derive(Clone, Copy)]
pub struct Own {
    /// Joined: until then the controls do nothing.
    pub joined: Memo<bool>,
    /// Unmuted with no microphone open: heard by nobody, so it shows
    /// muted, marked "No microphone", and a press opens the one chosen.
    pub none: Memo<bool>,
    /// Not heard: by one's choice, a moderator's, or for want of a
    /// microphone.
    pub muted: Memo<bool>,
    /// A microphone is opening.
    pub opening: Memo<bool>,
    /// Hearing no one: by one's choice or a moderator's.
    pub deafened: Memo<bool>,
    pub camera_on: Memo<bool>,
    /// Sharing one's screen, or asking the host to.
    pub sharing: Memo<bool>,
}

impl Own {
    /// One's own state in the window's call.
    pub fn of(ui: CallUi) -> Self {
        let me = Memo::new(move || ui.view.with(|v| v.as_ref().map(|v| v.me.clone())));
        Self {
            joined: Memo::new(move || me.get().is_some()),
            none: Memo::new(move || me.get().as_ref().is_some_and(no_microphone)),
            muted: Memo::new(move || me.get().as_ref().is_some_and(muted)),
            opening: Memo::new(move || {
                (me.get()).is_some_and(|m| m.microphone == MicrophoneState::Opening)
            }),
            deafened: Memo::new(move || {
                (me.get()).is_some_and(|m| m.deafened || m.server_deafened)
            }),
            camera_on: Memo::new(move || me.get().is_some_and(|m| m.camera != CameraState::Off)),
            sharing: Memo::new(move || me.get().is_some_and(|m| m.screen != CameraState::Off)),
        }
    }
}

/// Unmuted with no microphone open.
fn no_microphone(me: &SelfView) -> bool {
    !me.muted && !me.server_muted && me.microphone == MicrophoneState::Missing
}

/// Not heard, as the microphone control shows it.
fn muted(me: &SelfView) -> bool {
    me.muted || me.server_muted || no_microphone(me)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn me() -> SelfView {
        crate::call_test_views::call(&[]).me
    }

    #[test]
    fn with_no_microphone_one_shows_muted() {
        let mut m = me();
        assert!(!muted(&m) && !no_microphone(&m));
        m.microphone = MicrophoneState::Missing;
        assert!(no_microphone(&m) && muted(&m), "heard by nobody");
        m.muted = true;
        assert!(!no_microphone(&m) && muted(&m), "plain muted");
        m.muted = false;
        m.microphone = MicrophoneState::Open;
        m.server_muted = true;
        assert!(muted(&m), "a moderator's mute shows too");
    }
}
