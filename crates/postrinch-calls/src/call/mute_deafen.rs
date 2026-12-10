//! One's own mute and deafen as one asked for them (§9.5), apart from
//! any device: deafening mutes too, and undeafening goes back to muted or
//! not as one was before. The call's own audio keeps one
//! (`own_audio.rs`); the window keeps one for a call it may join again,
//! so that what one asks meanwhile follows the same rules.

/// One's mute and deafen, as asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MuteDeafen {
    /// As one asked last; true while deafened.
    muted: bool,
    deafened: bool,
    /// Whether one was muted before deafening, to be again after.
    muted_before_deafening: bool,
}

impl MuteDeafen {
    /// `muted` and `deafened`, as a call's view shows them
    /// ([`super::SelfView`]), with `muted_before_deafening`, what
    /// undeafening goes back to (read only while deafened). Deafened is
    /// muted too.
    pub fn new(muted: bool, deafened: bool, muted_before_deafening: bool) -> Self {
        Self {
            muted: muted || deafened,
            deafened,
            muted_before_deafening: if deafened {
                muted_before_deafening
            } else {
                muted
            },
        }
    }

    /// Muted, as one asked (and while deafened).
    pub fn muted(self) -> bool {
        self.muted
    }

    pub fn deafened(self) -> bool {
        self.deafened
    }

    /// Whether undeafening would leave one muted: as one was before
    /// deafening. While not deafened, the same as [`Self::muted`].
    pub fn muted_before_deafening(self) -> bool {
        if self.deafened {
            self.muted_before_deafening
        } else {
            self.muted
        }
    }

    /// Mute, or unmute: unmuting while deafened undeafens, as one asked
    /// to be heard.
    pub fn set_muted(&mut self, muted: bool) {
        self.muted = muted;
        if !muted {
            self.deafened = false;
        }
    }

    /// Deafen (muted with it), or undeafen, back to muted or not as one
    /// was before.
    pub fn set_deafened(&mut self, deafened: bool) {
        if self.deafened == deafened {
            return;
        }
        if deafened {
            self.muted_before_deafening = self.muted;
            self.muted = true;
        } else {
            self.muted = self.muted_before_deafening;
        }
        self.deafened = deafened;
    }

    /// No microphone to be heard through: muted, and still muted after
    /// an undeafen.
    pub(crate) fn mute_for_want_of_a_mic(&mut self) {
        self.muted = true;
        self.muted_before_deafening = true;
    }
}

#[cfg(test)]
mod tests {
    use super::MuteDeafen;

    #[test]
    fn undeafening_goes_back_to_the_mute_before_deafening() {
        let mut heard = MuteDeafen::new(false, false, true);
        assert!(
            !heard.muted_before_deafening(),
            "not deafened: the mute itself"
        );
        heard.set_deafened(true);
        assert!(heard.muted() && heard.deafened());
        assert!(!heard.muted_before_deafening());
        heard.set_deafened(false);
        assert!(!heard.muted() && !heard.deafened());

        let mut quiet = MuteDeafen::new(true, false, false);
        quiet.set_deafened(true);
        quiet.set_deafened(false);
        assert!(quiet.muted(), "muted before, muted after");
    }

    #[test]
    fn made_deafened_it_keeps_the_mute_from_before() {
        let mut again = MuteDeafen::new(true, true, false);
        assert!(again.muted());
        again.set_deafened(false);
        assert!(!again.muted(), "unmuted, as before deafening");
        let deafened = MuteDeafen::new(false, true, true);
        assert!(deafened.muted(), "deafened is muted too");
    }

    #[test]
    fn unmuting_while_deafened_undeafens() {
        let mut d = MuteDeafen::new(true, false, true);
        d.set_deafened(true);
        d.set_muted(false);
        assert!(!d.muted() && !d.deafened());
    }
}
