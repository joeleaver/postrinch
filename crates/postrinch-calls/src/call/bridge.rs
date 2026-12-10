//! Between the call's socket, on sync's tokio runtime, and its media, on
//! the window's thread.
//!
//! - **In:** a task on the runtime reads the call's news ([`CallEvents`])
//!   and hands each to the window's thread with rinch's
//!   `run_on_main_thread`. The engine there is `!Send` (rinch-rtc's peers
//!   and tracks are), so what crosses is its id: the main thread's
//!   registry ([`ENGINES`]) finds it, and news for an engine that is gone
//!   is dropped.
//! - **Out:** what the engine sends (signals, its own state, leaving) goes
//!   through one channel to one task holding the [`CallHandle`], which
//!   sends it in the order it was given: an offer never overtakes the
//!   update that allowed it, nor a candidate its description (§9.3, each
//!   pair's signals in order). The host's answer to an update comes back
//!   to the window's thread as news does, but from this other task: it
//!   may overtake news the host sent before it, or follow news sent
//!   after. So the answer only says whether the update was taken; what
//!   the host holds of oneself (a moderator's `serverMuted` above all) is
//!   read from the news alone, which comes in the host's order.
//!
//! Leaving goes at once, from a task of its own ([`Bridge::leave`]), and
//! what was queued before it and not yet taken to be sent is dropped. One
//! taken just as the leave goes may still race it to the socket: the host
//! refuses it (one is no longer in the call), and the ended engine
//! ignores the answer. When the engine drops, the channel closes, the task ends, and with it
//! the last handle: the call is left.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Weak;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use postrinch_ofscp::ofscp_core::wire::{CallParticipant, ErrorCode, Signal, SignalPeer};
use postrinch_ofscp::ws::RequestError;
use postrinch_social::{CallEvents, CallHandle, CallNews, SelfChange, SocialError, said};
use std::future::Future;
use std::time::Duration;

use tokio::sync::{mpsc, oneshot};

use super::engine::Engine;

/// What the engine sends on the call's socket, in order.
pub(crate) enum Out {
    Signal(SignalPeer, Signal),
    Update(SelfChange),
}

/// How long leaving waits for the host to hear it.
const LEAVE_WAIT: Duration = Duration::from_secs(2);

/// A call being left: whether the host heard.
#[must_use = "await `heard` to wait for the host, or drop it not to"]
pub struct Leaving(oneshot::Receiver<bool>);

impl Leaving {
    /// Left already: nothing more goes to the host.
    pub(crate) fn done() -> Self {
        Self(oneshot::channel().1)
    }

    /// Wait until the host heard one leave (`true`), or would not, or
    /// [`LEAVE_WAIT`] passed with no answer (`false`).
    pub async fn heard(self) -> bool {
        self.0.await.unwrap_or(false)
    }
}

/// What comes back to the engine.
pub(crate) enum Back {
    News(CallNews),
    /// The host's answer to an update of one's own state.
    Updated(SelfChange, Result<CallParticipant, Refusal>),
    /// The news has ended: the call was left, or its line is gone.
    Over,
}

/// Why the host didn't take an update.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Refusal {
    /// `video_limit` (§9.5).
    VideoLimit,
    /// The line was down, or went down before the host answered: what
    /// one's own state should be is sent again once it is back (§9.3).
    /// In words, for a camera that was not turned on.
    Down(String),
    /// Anything else, in words to show.
    Other(String),
}

impl Refusal {
    fn of(error: &SocialError) -> Self {
        match error {
            SocialError::Transport(e) if e.code() == Some(ErrorCode::VideoLimit) => {
                Self::VideoLimit
            }
            SocialError::CallReconnecting | SocialError::Socket(RequestError::Closed(_)) => {
                Self::Down(said(error))
            }
            other => Self::Other(said(other)),
        }
    }
}

thread_local! {
    /// The window thread's engines, by id.
    static ENGINES: RefCell<HashMap<u64, Weak<Engine>>> = RefCell::new(HashMap::new());
}

/// A new engine's id.
pub(crate) fn next_id() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// Make `engine` reachable from the runtime's tasks, under `id`.
pub(crate) fn register(id: u64, engine: Weak<Engine>) {
    ENGINES.with(|e| e.borrow_mut().insert(id, engine));
}

/// Forget engine `id`: what still comes for it is dropped.
pub(crate) fn unregister(id: u64) {
    // `try_with`: an engine dropped as the thread ends finds no registry.
    let _ = ENGINES.try_with(|e| e.borrow_mut().remove(&id));
}

/// Hand `back` to engine `id` on the window's thread.
fn deliver(id: u64, back: Back) {
    rinch_core::run_on_main_thread(move || {
        let engine = ENGINES.with(|e| e.borrow().get(&id).and_then(Weak::upgrade));
        if let Some(engine) = engine {
            engine.back(back);
        }
    });
}

/// The engine's way out to the call's socket.
pub(crate) struct Bridge {
    out: mpsc::UnboundedSender<Out>,
    /// Set as the leave is sent: the outbox sends nothing more.
    left: Arc<AtomicBool>,
    handle: CallHandle,
    runtime: tokio::runtime::Handle,
}

impl Bridge {
    /// Start the two tasks on `runtime` for engine `id`.
    pub(crate) fn start(
        id: u64,
        handle: CallHandle,
        mut events: CallEvents,
        runtime: &tokio::runtime::Handle,
    ) -> Self {
        runtime.spawn(async move {
            while let Some(news) = events.recv().await {
                deliver(id, Back::News(news));
            }
            deliver(id, Back::Over);
        });
        let (out, outbox) = mpsc::unbounded_channel::<Out>();
        let left = Arc::new(AtomicBool::new(false));
        let sending = handle.clone();
        runtime.spawn(send_in_order(outbox, left.clone(), move |next| {
            let handle = sending.clone();
            async move {
                match next {
                    Out::Signal(to, signal) => {
                        // A signal refused or lost while the line is down
                        // is made good by the rejoin (§9.3): nothing to
                        // answer here.
                        if let Err(e) = handle.signal(to, signal).await {
                            tracing::debug!(error = %e, "a call signal was not sent");
                        }
                    }
                    Out::Update(change) => {
                        let result = handle.update(change).await;
                        deliver(
                            id,
                            Back::Updated(change, result.map_err(|e| Refusal::of(&e))),
                        );
                    }
                }
            }
        }));
        Self {
            out,
            left,
            handle,
            runtime: runtime.clone(),
        }
    }

    /// Leave the call now, not after what waits to be sent: an update
    /// still waiting for its answer would hold the leave back, and
    /// nothing sent after it matters once one is gone. The leave goes on
    /// to the end; the [`Leaving`] stops waiting for it after
    /// [`LEAVE_WAIT`].
    pub(crate) fn leave(&self) -> Leaving {
        self.left.store(true, Ordering::Release);
        let (heard, leaving) = oneshot::channel();
        let handle = self.handle.clone();
        let runtime = self.runtime.clone();
        self.runtime.spawn(async move {
            let left = runtime.spawn(async move { handle.leave().await });
            let answer = tokio::time::timeout(LEAVE_WAIT, left).await;
            let took = match answer {
                Ok(Ok(Ok(()))) => true,
                Ok(Ok(Err(e))) => {
                    tracing::debug!(error = %e, "leaving the call");
                    false
                }
                Ok(Err(e)) => {
                    tracing::debug!(error = %e, "leaving the call stopped");
                    false
                }
                Err(_) => {
                    tracing::info!("the host did not hear the call left in {LEAVE_WAIT:?}");
                    false
                }
            };
            let _ = heard.send(took);
        });
        Leaving(leaving)
    }

    /// Send `out`, after everything sent before it. Once the call is left
    /// nothing goes.
    pub(crate) fn send(&self, out: Out) {
        let _ = self.out.send(out);
    }
}

/// Send what comes through `outbox` with `send`, each after the one
/// before it is done, until the outbox closes or the call is `left`: what
/// was queued before the leave and is taken after it is dropped, with all
/// that follows it.
async fn send_in_order<F, Sent>(
    mut outbox: mpsc::UnboundedReceiver<Out>,
    left: Arc<AtomicBool>,
    mut send: F,
) where
    F: FnMut(Out) -> Sent,
    Sent: Future<Output = ()>,
{
    while let Some(next) = outbox.recv().await {
        if left.load(Ordering::Acquire) {
            break;
        }
        send(next).await;
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use super::*;

    fn muted(muted: bool) -> Out {
        Out::Update(SelfChange {
            muted: Some(muted),
            ..SelfChange::default()
        })
    }

    /// Two updates queued; the leave comes while the first is on its way:
    /// the second never goes.
    #[test]
    fn nothing_queued_goes_after_the_leave() {
        let (out, outbox) = mpsc::unbounded_channel();
        out.send(muted(true)).unwrap();
        out.send(muted(false)).unwrap();
        drop(out);
        let left = Arc::new(AtomicBool::new(false));
        let sent = Rc::new(RefCell::new(Vec::new()));
        let (leaving, log) = (left.clone(), sent.clone());
        let run = send_in_order(outbox, left, move |next| {
            if let Out::Update(change) = next {
                log.borrow_mut().push(change.muted);
            }
            // The leave, while this one waits for its answer.
            leaving.store(true, Ordering::Release);
            async {}
        });
        tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap()
            .block_on(run);
        assert_eq!(*sent.borrow(), [Some(true)]);
    }

    /// Not left: everything goes, in order.
    #[test]
    fn everything_goes_in_order_until_the_leave() {
        let (out, outbox) = mpsc::unbounded_channel();
        out.send(muted(true)).unwrap();
        out.send(muted(false)).unwrap();
        drop(out);
        let sent = Rc::new(RefCell::new(Vec::new()));
        let log = sent.clone();
        let run = send_in_order(outbox, Arc::default(), move |next| {
            if let Out::Update(change) = next {
                log.borrow_mut().push(change.muted);
            }
            async {}
        });
        tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap()
            .block_on(run);
        assert_eq!(*sent.borrow(), [Some(true), Some(false)]);
    }
}
