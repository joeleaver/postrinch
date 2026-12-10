//! Opening one's microphone during the call (§9.4, §9.5): the device is
//! the only thing an open changes. What one asked for (muted, deafened)
//! stays as it is meanwhile, and `own_audio.rs` decides what the
//! microphone sends and what the host is told once it is open; only the
//! microphone asked for last is put in use.

use std::future::Future;
use std::rc::Rc;

use super::engine::Engine;
use super::own_audio::{Opened, Ticket};
use crate::{DeviceProblem, Microphone};

impl Engine {
    /// Use `mic`, open already, from now on, on every connection, without
    /// renegotiating where one was sent before (§9.4: `replaceTrack`). It
    /// supersedes any microphone still opening. Once the call is over it
    /// is not kept: dropped here, the device closes.
    pub(crate) fn switch_microphone(self: &Rc<Self>, mic: Microphone) {
        if self.ended() {
            return;
        }
        let replaced = self.own_audio(|a| a.use_now(mic));
        drop(replaced);
        self.mic_in_use();
    }

    /// Be heard through the microphone `opening` opens, once it is open,
    /// if it is still the one asked for last and the call goes on. The
    /// view says the microphone is opening meanwhile.
    ///
    /// Comes to an error only for that last microphone, when it would
    /// not open: with none in use, one is muted again. A microphone
    /// superseded, or opened after the call, is let go and comes to
    /// `Ok`, as there is nothing to say of it.
    pub(crate) fn use_microphone(
        self: &Rc<Self>,
        opening: impl Future<Output = Result<Microphone, DeviceProblem>> + 'static,
    ) -> impl Future<Output = Result<(), DeviceProblem>> + 'static {
        let ticket = (!self.ended()).then(|| {
            let ticket = self.st.borrow_mut().audio.ask();
            self.changed();
            ticket
        });
        let engine = Rc::downgrade(self);
        async move {
            let Some(ticket) = ticket else {
                return Ok(());
            };
            let opened = opening.await;
            match engine.upgrade() {
                Some(engine) => engine.microphone_opened(ticket, opened),
                None => Ok(()),
            }
        }
    }

    /// The open of `ticket` finished: one's own state, unchanged, now
    /// meets the device as it stands.
    fn microphone_opened(
        self: &Rc<Self>,
        ticket: Ticket,
        opened: Result<Microphone, DeviceProblem>,
    ) -> Result<(), DeviceProblem> {
        if self.ended() {
            return Ok(());
        }
        match self.own_audio(|a| a.opened(ticket, opened)) {
            Opened::Used(replaced) => {
                drop(replaced);
                self.mic_in_use();
                Ok(())
            }
            Opened::Superseded(unused) => {
                drop(unused);
                Ok(())
            }
            Opened::Failed(problem) => Err(problem),
        }
    }

    /// A microphone was put in use: follow its voice, and put it on every
    /// connection.
    fn mic_in_use(self: &Rc<Self>) {
        self.listen_to_mic();
        self.apply_audio();
        self.attach_all();
        self.changed();
    }
}
