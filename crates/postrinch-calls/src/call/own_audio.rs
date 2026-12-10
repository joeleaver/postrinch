//! One's own microphone, mute and deafen (§9.5), as two things kept
//! apart: what one asked for last (muted, deafened), and where the device
//! is (no microphone, one opening, one open). What the microphone sends
//! and what the host is told follow from both, here alone, so that:
//!
//! - the host never hears `muted: false` while no microphone is open:
//!   unmuted with none, one is still told muted until one opens;
//! - a microphone opening finishes into the state one is in *then*: it is
//!   put in use, and sends only if one still wants to be heard. It never
//!   applies a mute or deafen of its own, so a Mute or Deafen pressed
//!   while it opened holds;
//! - only the microphone asked for last is ever put in use: an earlier
//!   one that opens later is let go;
//! - a microphone in use that goes away (unplugged) is let go, and one is
//!   muted, as with one that would not open; one that went away after
//!   another replaced it changes nothing.
//!
//! Generic over the device, so the rules are tested with none.

use postrinch_social::SelfChange;

use super::view::MicrophoneState;

/// One's own audio, as asked for and as the device stands.
#[derive(Debug)]
pub(crate) struct OwnAudio<M> {
    /// As one asked last; true while deafened.
    muted: bool,
    deafened: bool,
    /// Whether one was muted before deafening, to be again after.
    muted_before_deafening: bool,
    mic: Option<M>,
    /// The ticket `mic` was put in use under: what its going away is
    /// matched by.
    using: u64,
    /// The open asked for last, while it is under way.
    opening: Option<u64>,
    /// The opens asked for so far.
    asked: u64,
}

/// An open asked for: what its result is handed back with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Ticket(u64);

/// What an open came to. A microphone handed back is out of use, to be
/// dropped (which closes it) once nothing is borrowed.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Opened<M, E> {
    /// The microphone is in use now, in place of the one handed back.
    Used(Option<M>),
    /// Another was asked for since, or put in use, or the call is over:
    /// the one that opened is handed back.
    Superseded(Option<M>),
    /// It would not open. With no microphone to fall back on, one is
    /// muted again, as one is heard by nobody.
    Failed(E),
}

/// What the host should hold of one's own audio (§9.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Told {
    pub(crate) muted: bool,
    pub(crate) deafened: bool,
}

impl Told {
    /// The `call.update` that takes the host from `self` to `now`; empty
    /// if nothing changed. Deafening always says muted with it, as §9.5
    /// asks of a client; undeafening and unmuting go in one command, as
    /// the host refuses `muted: false` while deafened.
    pub(crate) fn change_to(self, now: Told) -> SelfChange {
        let differs = |was: bool, is: bool| (was != is).then_some(is);
        let deafened = differs(self.deafened, now.deafened);
        let muted = match deafened {
            Some(true) => Some(true),
            _ => differs(self.muted, now.muted),
        };
        SelfChange {
            muted,
            deafened,
            ..SelfChange::default()
        }
    }
}

impl<M> OwnAudio<M> {
    /// As joined: `muted` and `deafened` as the host admitted one, with
    /// `mic` if one was open (in use under the first ticket).
    pub(crate) fn new(muted: bool, deafened: bool, mic: Option<M>) -> Self {
        Self {
            muted: muted || deafened,
            deafened,
            muted_before_deafening: muted,
            mic,
            using: 1,
            opening: None,
            asked: 1,
        }
    }

    /// Muted, as one asked (and while deafened).
    pub(crate) fn muted(&self) -> bool {
        self.muted
    }

    pub(crate) fn deafened(&self) -> bool {
        self.deafened
    }

    pub(crate) fn mic(&self) -> Option<&M> {
        self.mic.as_ref()
    }

    /// The microphone in use, with the ticket it is in use under: what
    /// [`lost`](Self::lost) is to be told if it goes away.
    pub(crate) fn in_use(&self) -> Option<(Ticket, &M)> {
        self.mic.as_ref().map(|mic| (Ticket(self.using), mic))
    }

    /// Where the microphone is: an open under way shows, even with
    /// another still in use until it is done.
    pub(crate) fn microphone(&self) -> MicrophoneState {
        match (&self.opening, &self.mic) {
            (Some(_), _) => MicrophoneState::Opening,
            (None, Some(_)) => MicrophoneState::Open,
            (None, None) => MicrophoneState::Missing,
        }
    }

    /// Whether the microphone should send, as far as one's own state
    /// goes (a moderator's mute is the engine's to add).
    pub(crate) fn sending(&self) -> bool {
        !self.muted && !self.deafened && self.mic.is_some()
    }

    /// What the host should hold: muted unless a microphone sends.
    pub(crate) fn told(&self) -> Told {
        Told {
            muted: self.muted || self.deafened || self.mic.is_none(),
            deafened: self.deafened,
        }
    }

    /// Mute, or unmute: unmuting while deafened undeafens, as one asked
    /// to be heard.
    pub(crate) fn set_muted(&mut self, muted: bool) {
        self.muted = muted;
        if !muted {
            self.deafened = false;
        }
    }

    /// Deafen (muted with it), or undeafen, back to muted or not as one
    /// was before.
    pub(crate) fn set_deafened(&mut self, deafened: bool) {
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

    /// A microphone is to open: any open asked for before is superseded.
    pub(crate) fn ask(&mut self) -> Ticket {
        self.asked += 1;
        self.opening = Some(self.asked);
        Ticket(self.asked)
    }

    /// Use `mic`, open already: it supersedes any open under way. The one
    /// it replaces is handed back, to be let go.
    pub(crate) fn use_now(&mut self, mic: M) -> Option<M> {
        let ticket = self.ask();
        self.opening = None;
        self.put_in_use(ticket, mic)
    }

    fn put_in_use(&mut self, ticket: Ticket, mic: M) -> Option<M> {
        self.using = ticket.0;
        self.mic.replace(mic)
    }

    /// The open of `ticket` finished with `result`.
    pub(crate) fn opened<E>(&mut self, ticket: Ticket, result: Result<M, E>) -> Opened<M, E> {
        if self.opening != Some(ticket.0) {
            return Opened::Superseded(result.ok());
        }
        self.opening = None;
        match result {
            Ok(mic) => Opened::Used(self.put_in_use(ticket, mic)),
            Err(problem) => {
                if self.mic.is_none() {
                    self.mute_for_want_of_a_mic();
                }
                Opened::Failed(problem)
            }
        }
    }

    /// The microphone put in use under `ticket` went away. If it is still
    /// the one in use, it is handed back to be let go, and one is muted:
    /// heard by nobody, one is not left looking heard. An open under way
    /// goes on. A microphone replaced already changes nothing (`None`).
    pub(crate) fn lost(&mut self, ticket: Ticket) -> Option<M> {
        if self.using != ticket.0 {
            return None;
        }
        let gone = self.mic.take()?;
        self.mute_for_want_of_a_mic();
        Some(gone)
    }

    /// No microphone to be heard through: muted, and still muted after
    /// an undeafen.
    fn mute_for_want_of_a_mic(&mut self) {
        self.muted = true;
        self.muted_before_deafening = true;
    }

    /// The call is over: nothing opening is put in use, and the
    /// microphone is handed back to be let go.
    pub(crate) fn end(&mut self) -> Option<M> {
        self.opening = None;
        self.mic.take()
    }
}

#[cfg(test)]
#[path = "own_audio_tests.rs"]
mod tests;
