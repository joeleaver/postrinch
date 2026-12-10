//! A call with nothing behind it, for `call_join`'s tests: a host whose
//! answers to joins the test gives by hand, in any order, and media that
//! keeps what was asked of it.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use postrinch_calls::{CallView, Camera, DeviceProblem, Line};
use postrinch_social::{CallEnd, JoinOptions};
use postrinch_store::PlaceRef;

use crate::call_line::{Answer, InCall, Joined, Opening};
use crate::call_ui::Reach;

thread_local! {
    /// The joins asked of the host, oldest first, each waiting for its
    /// answer.
    static ASKED: RefCell<Vec<Asked>> = const { RefCell::new(Vec::new()) };
}

/// A join asked of the fake host.
pub struct Asked {
    pub place: PlaceRef,
    pub options: JoinOptions,
    pub answer: Answer,
}

/// The real reach, but for the fake host.
pub fn reach() -> Reach {
    ASKED.with(|a| a.borrow_mut().clear());
    Reach {
        join: |place, options, answer| {
            let asked = Asked {
                place,
                options,
                answer,
            };
            ASKED.with(|a| a.borrow_mut().push(asked));
            true
        },
        ..Reach::REAL
    }
}

/// The joins asked and not yet answered, oldest first.
pub fn asked() -> Vec<Asked> {
    ASKED.with(|a| std::mem::take(&mut *a.borrow_mut()))
}

/// A joined call's media, kept to look at.
pub struct Fake {
    pub view: RefCell<CallView>,
    /// Whether a microphone is in the call.
    pub microphone: Cell<bool>,
    /// What opening a microphone comes to.
    pub opens: RefCell<Result<(), DeviceProblem>>,
    /// Whether it was left, and how.
    pub left: Cell<bool>,
    pub left_quitting: Cell<bool>,
    changed: RefCell<Option<Box<dyn FnMut()>>>,
}

impl Fake {
    /// Joined muted, with no microphone, and nobody else in the call.
    pub fn new() -> Rc<Self> {
        let mut view = crate::call_test_views::call(&[]);
        view.me.muted = true;
        Rc::new(Self {
            view: RefCell::new(view),
            microphone: Cell::new(false),
            opens: RefCell::new(Ok(())),
            left: Cell::new(false),
            left_quitting: Cell::new(false),
            changed: RefCell::new(None),
        })
    }

    /// The host's yes to a join, starting this; `started` says whether it
    /// was, and it is dropped with the answer if it was not.
    pub fn joined(self: &Rc<Self>, started: Rc<Cell<bool>>) -> Joined {
        let fake = self.clone();
        Box::new(move |microphone| {
            started.set(true);
            fake.microphone.set(microphone.is_some());
            Ok(fake as Rc<dyn InCall>)
        })
    }

    pub fn muted(&self) -> bool {
        self.view.borrow().me.muted
    }

    /// The call ends as `end` says.
    pub fn end(&self, end: CallEnd) {
        self.view.borrow_mut().line = Line::Ended(end);
        self.tell();
    }

    fn tell(&self) {
        let changed = self.changed.borrow_mut().take();
        if let Some(mut changed) = changed {
            changed();
            *self.changed.borrow_mut() = Some(changed);
        }
    }
}

impl InCall for Fake {
    fn view(&self) -> CallView {
        self.view.borrow().clone()
    }

    fn on_change(&self, changed: Box<dyn FnMut()>) {
        *self.changed.borrow_mut() = Some(changed);
    }

    fn set_muted(&self, muted: bool) {
        self.view.borrow_mut().me.muted = muted;
    }

    fn set_deafened(&self, deafened: bool) {
        self.view.borrow_mut().me.deafened = deafened;
    }

    fn set_camera(&self, _camera: Option<Camera>) {}

    fn has_microphone(&self) -> bool {
        self.microphone.get()
    }

    fn use_microphone(self: Rc<Self>, _id: Option<String>) -> Opening {
        Box::pin(async move {
            let opened = self.opens.borrow().clone();
            if opened.is_ok() {
                self.microphone.set(true);
            }
            opened
        })
    }

    fn dismiss(&self) {}

    fn leave(&self) {
        self.left.set(true);
    }

    fn started_at(&self) -> jiff::Timestamp {
        jiff::Timestamp::from_second(1_700_000_000).expect("a time")
    }

    fn channel(&self) -> Option<String> {
        None
    }

    fn leave_before_quitting(&self, _wait: Duration) {
        self.left_quitting.set(true);
    }
}

/// Dropped, it says so: what a fake answer holds, to see it let go.
pub struct DropFlag(pub Rc<Cell<bool>>);

impl Drop for DropFlag {
    fn drop(&mut self) {
        self.0.set(true);
    }
}
