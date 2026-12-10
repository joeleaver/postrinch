//! Hooks for postrinch-calls' own tests (the `testing` feature, which only
//! they turn on; `#[doc(hidden)]`, not API), as rinch-rtc keeps its own:
//! they make a race the tests need happen at a known point rather than
//! whenever the threads happen to meet.

use std::cell::RefCell;
use std::rc::Rc;

use tokio::sync::watch;

thread_local! {
    /// The hold of the moment, on the window's thread (a call's media
    /// lives there, and so do the tests that drive it).
    static HOLD: RefCell<Option<Rc<Gate>>> = const { RefCell::new(None) };
}

struct Gate {
    /// An attach has reached the point it is held at.
    reached: watch::Sender<bool>,
    /// The hold was released: attaches go on.
    open: watch::Sender<bool>,
}

/// Holds every attach of one's camera to a connection at one point: just
/// after the camera has been put on the connection, before the attach asks
/// whether the camera was turned off meanwhile. A test turns the camera
/// off there, as the person might while rinch-rtc makes the camera's
/// section. Released by [`AttachHold::release`] or when dropped.
pub fn hold_camera_attach() -> AttachHold {
    let gate = Rc::new(Gate {
        reached: watch::Sender::new(false),
        open: watch::Sender::new(false),
    });
    HOLD.with(|hold| *hold.borrow_mut() = Some(gate.clone()));
    AttachHold { gate }
}

/// A hold of [`hold_camera_attach`].
pub struct AttachHold {
    gate: Rc<Gate>,
}

impl AttachHold {
    /// Whether an attach has reached the hold.
    pub fn reached(&self) -> bool {
        *self.gate.reached.borrow()
    }

    /// Let held attaches go on, and later ones pass.
    pub fn release(self) {}
}

impl Drop for AttachHold {
    fn drop(&mut self) {
        self.gate.open.send_replace(true);
        HOLD.with(|hold| {
            let mut hold = hold.borrow_mut();
            if hold.as_ref().is_some_and(|g| Rc::ptr_eq(g, &self.gate)) {
                *hold = None;
            }
        });
    }
}

/// Where an attach has just put one's camera on a connection: wait here
/// while a test holds attaches. Nothing to wait for otherwise.
pub(crate) async fn camera_attached() {
    let Some(gate) = HOLD.with(|hold| hold.borrow().clone()) else {
        return;
    };
    gate.reached.send_replace(true);
    let mut open = gate.open.subscribe();
    // `gate` keeps the sender alive: this ends only on a release.
    let _ = open.wait_for(|open| *open).await;
}
