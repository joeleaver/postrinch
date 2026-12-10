//! Opening one's microphone during the call (§9.4, §9.5): the device is
//! the only thing an open changes. What one asked for (muted, deafened)
//! stays as it is meanwhile, and `own_audio.rs` decides what the
//! microphone sends and what the host is told once it is open; only the
//! microphone asked for last is put in use. A microphone in use that
//! goes away (unplugged) is let go, and one is muted and told so.

use std::future::Future;
use std::pin::pin;
use std::rc::Rc;
use std::task::Poll;
use std::time::Duration;

use super::engine::Engine;
use super::own_audio::{Opened, Ticket};
use super::view::Notice;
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
    /// not open, or hadn't within `wait` ([`DeviceProblem::TimedOut`]: the
    /// open is dropped): with none in use, one is muted again. A
    /// microphone superseded, or opened after the call, is let go and
    /// comes to `Ok`, as there is nothing to say of it.
    pub(crate) fn use_microphone(
        self: &Rc<Self>,
        opening: impl Future<Output = Result<Microphone, DeviceProblem>> + 'static,
        wait: Duration,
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
            let opened = within(wait, opening).await;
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

    /// A microphone was put in use: follow its voice and whether it goes
    /// away, and put it on every connection.
    fn mic_in_use(self: &Rc<Self>) {
        self.listen_to_mic();
        self.apply_audio();
        self.attach_all();
        self.changed();
        self.watch_mic();
    }

    /// Hear of it if the microphone in use goes away (unplugged), under
    /// the ticket it is in use under, so that one which has been replaced
    /// by then changes nothing. One gone already, before this was asked,
    /// is lost now.
    pub(crate) fn watch_mic(self: &Rc<Self>) {
        let (ticket, gone) = {
            let st = self.st.borrow();
            let Some((ticket, mic)) = st.audio.in_use() else {
                return;
            };
            let engine = Rc::downgrade(self);
            rinch_core::unowned(|| {
                mic.on_ended(move || {
                    if let Some(engine) = engine.upgrade() {
                        engine.microphone_lost(ticket);
                    }
                });
            });
            (ticket, mic.ended())
        };
        if gone {
            self.microphone_lost(ticket);
        }
    }

    /// The microphone in use under `ticket` went away: if it is still the
    /// one in use, one is muted (the host is told), the person hears why,
    /// and the microphone is let go. An open under way goes on.
    fn microphone_lost(&self, ticket: Ticket) {
        if self.ended() {
            return;
        }
        let Some(gone) = self.own_audio(|a| a.lost(ticket)) else {
            return;
        };
        // The connections keep the ended track until another microphone
        // is put in use (`mic_in_use` attaches it): it sends nothing.
        drop(gone);
        self.st.borrow_mut().notices.push(Notice::MicrophoneLost);
        self.changed();
    }
}

/// `opening`'s result, or [`DeviceProblem::TimedOut`] once `wait` has
/// passed first; `opening` is dropped then. A device that opens after
/// that has no handle left, and rinch-rtc closes it.
async fn within(
    wait: Duration,
    opening: impl Future<Output = Result<Microphone, DeviceProblem>>,
) -> Result<Microphone, DeviceProblem> {
    let mut opening = pin!(opening);
    let mut timer = pin!(rinch_core::sleep(wait));
    std::future::poll_fn(|cx| {
        if let Poll::Ready(opened) = opening.as_mut().poll(cx) {
            return Poll::Ready(opened);
        }
        timer
            .as_mut()
            .poll(cx)
            .map(|()| Err(DeviceProblem::TimedOut))
    })
    .await
}
