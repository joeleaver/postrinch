//! Who is told when an open device goes away. rinch-rtc keeps one
//! `on_ended` handler per track, the last registered, but a device can be
//! held by several at once (the getting-ready screen and the call's engine
//! may both follow the microphone Join hands on), and each must hear that
//! it was unplugged. So a device registers one handler with rinch-rtc as
//! it opens, and that tells everyone registered here, each as rinch-rtc
//! would have: under the owner and callback frame it was registered in,
//! in a batch, and not once that owner is gone.

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use rinch_core::{CallbackFrame, Owner, batch, current_owner, unowned};
use rinch_rtc::media::LocalTrack;

/// The handlers of one open device, shared by its clones.
#[derive(Default)]
pub(super) struct Ended {
    handlers: RefCell<Vec<Handler>>,
}

/// One registration, with where it was made.
struct Handler {
    owner: Option<Owner>,
    frame: CallbackFrame,
    ended: Box<dyn FnMut()>,
}

impl Handler {
    /// Whether the component that registered it unmounted.
    fn dead(&self) -> bool {
        self.owner.as_ref().is_some_and(|o| !o.is_alive())
    }
}

impl Ended {
    /// Follow `track`'s end. rinch-rtc's handler holds this weakly: once
    /// every clone of the device is gone, nobody is left to tell (a
    /// connection may still hold the bare track).
    pub(super) fn follow(track: &LocalTrack) -> Rc<Self> {
        let ended = Rc::new(Self::default());
        let weak: Weak<Self> = Rc::downgrade(&ended);
        // The one handler lives as long as the track, whoever opened it.
        unowned(|| {
            track.on_ended(move || {
                if let Some(ended) = weak.upgrade() {
                    ended.fire();
                }
            });
        });
        ended
    }

    /// Call `ended` when the device goes away, with the others registered.
    /// Kept until the component registering it unmounts.
    pub(super) fn add(&self, ended: impl FnMut() + 'static) {
        let mut handlers = self.handlers.borrow_mut();
        handlers.retain(|h| !h.dead());
        handlers.push(Handler {
            owner: current_owner(),
            frame: CallbackFrame::current(),
            ended: Box::new(ended),
        });
    }

    /// The device went away: tell each handler whose owner is still there.
    /// A track ends once, so they are let go after. Taken out first, so a
    /// handler may register another (not called: it came after the end).
    fn fire(&self) {
        let handlers = std::mem::take(&mut *self.handlers.borrow_mut());
        for mut handler in handlers {
            if handler.dead() {
                continue;
            }
            let _frame = handler.frame.enter();
            let ended = &mut handler.ended;
            match &handler.owner {
                Some(owner) => batch(|| owner.run(ended)),
                None => batch(|| unowned(ended)),
            }
        }
    }
}

impl std::fmt::Debug for Ended {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Ended")
            .field("handlers", &self.handlers.borrow().len())
            .finish()
    }
}
