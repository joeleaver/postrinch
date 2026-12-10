//! A call with nothing behind it, for `call_join`'s tests: a host whose
//! answers to joins the test gives by hand, in any order, and media that
//! keeps what was asked of it.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use postrinch_calls::{
    CallView, Camera, CameraState, DeviceProblem, Line, MicrophoneState, MuteDeafen, Screen,
};
use postrinch_social::{CallEnd, JoinOptions};
use postrinch_store::PlaceRef;

use tokio::sync::oneshot;

use crate::call_line::{Answer, Bring, InCall, Joined, Left, Opening, Rejoined};
use crate::call_ui::Reach;

thread_local! {
    /// The joins asked of the host, oldest first, each waiting for its
    /// answer.
    static ASKED: RefCell<Vec<Asked>> = const { RefCell::new(Vec::new()) };
    /// The joins again asked of the host, oldest first.
    static REJOINS: RefCell<Vec<AskedRejoin>> = const { RefCell::new(Vec::new()) };
    /// The cameras asked to open, by id, oldest first.
    static CAMERAS: RefCell<Vec<Option<String>>> = const { RefCell::new(Vec::new()) };
    /// The camera openings not yet finished, oldest first. There is no
    /// device here: one let go without [`finish_camera`] fails.
    static CAMERA_OPENS: RefCell<Vec<oneshot::Sender<Camera>>> = const { RefCell::new(Vec::new()) };
    /// The screen shares asked for (the picker open), not yet finished,
    /// oldest first. One let go without [`finish_screen`] is cancelled.
    static SCREEN_OPENS: RefCell<Vec<oneshot::Sender<Screen>>> = const { RefCell::new(Vec::new()) };
}

/// A join again asked of the fake host.
pub struct AskedRejoin {
    pub place: PlaceRef,
    pub call: String,
    pub options: JoinOptions,
    pub answer: Rejoined,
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
    REJOINS.with(|a| a.borrow_mut().clear());
    CAMERAS.with(|a| a.borrow_mut().clear());
    CAMERA_OPENS.with(|a| a.borrow_mut().clear());
    SCREEN_OPENS.with(|a| a.borrow_mut().clear());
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
        rejoin: |place, call, options, answer| {
            let asked = AskedRejoin {
                place,
                call,
                options,
                answer,
            };
            REJOINS.with(|a| a.borrow_mut().push(asked));
            true
        },
        camera: |id| {
            CAMERAS.with(|a| a.borrow_mut().push(id));
            let (open, opened) = oneshot::channel();
            CAMERA_OPENS.with(|a| a.borrow_mut().push(open));
            Box::pin(async { opened.await.map_err(|_| DeviceProblem::Missing) })
        },
        screen: || {
            let (open, opened) = oneshot::channel();
            SCREEN_OPENS.with(|a| a.borrow_mut().push(open));
            Box::pin(async { opened.await.map_err(|_| DeviceProblem::Refused) })
        },
        ..Reach::REAL
    }
}

/// The joins asked and not yet answered, oldest first.
pub fn asked() -> Vec<Asked> {
    ASKED.with(|a| std::mem::take(&mut *a.borrow_mut()))
}

/// The joins again asked and not yet answered, oldest first.
pub fn rejoins() -> Vec<AskedRejoin> {
    REJOINS.with(|a| std::mem::take(&mut *a.borrow_mut()))
}

/// Finish the oldest camera opening not yet finished, with a camera that
/// has no device behind it.
pub fn finish_camera() {
    let options = postrinch_calls::VideoSourceOptions {
        width: 64,
        height: 48,
        fps: 30,
    };
    let (camera, _writer) = Camera::drawn(options).expect("a drawn camera");
    let open = CAMERA_OPENS.with(|a| a.borrow_mut().remove(0));
    assert!(open.send(camera).is_ok(), "the opening was still waited on");
}

/// Finish the oldest screen share asked for and not yet finished, as if
/// the person picked a screen: a drawn one stands in for the portal's.
/// What it gives says whether the share is let go (`is_ended`): once
/// nothing holds it, its track ends.
pub fn finish_screen() -> postrinch_calls::VideoSourceWriter {
    let options = postrinch_calls::VideoSourceOptions {
        width: 64,
        height: 48,
        fps: 15,
    };
    let (screen, writer) = Screen::drawn(options).expect("a drawn screen");
    let open = SCREEN_OPENS.with(|a| a.borrow_mut().remove(0));
    assert!(open.send(screen).is_ok(), "the share was still waited on");
    writer
}

/// How many screen shares are asked for and not yet finished: the
/// picker is open.
pub fn screens_asked() -> usize {
    SCREEN_OPENS.with(|a| a.borrow().len())
}

/// The cameras asked to open so far, by id, oldest first.
pub fn cameras() -> Vec<Option<String>> {
    CAMERAS.with(|a| std::mem::take(&mut *a.borrow_mut()))
}

/// The id of every fake call at its host.
pub const CALL_ID: &str = "c1";

/// A microphone asked to open, waiting for the test to finish it.
pub struct AskedOpen {
    pub id: Option<String>,
    finish: oneshot::Sender<Result<(), DeviceProblem>>,
}

/// A joined call's media, kept to look at. Mute and deafen follow the
/// media's own rules ([`MuteDeafen`], tested in `postrinch-calls`).
pub struct Fake {
    pub view: RefCell<CallView>,
    /// The microphones asked to open, oldest first, not yet finished.
    pub opens: RefCell<Vec<AskedOpen>>,
    /// Whether it was left, and how.
    pub left: Cell<bool>,
    pub left_quitting: Cell<bool>,
    /// Mute and deafen, as asked.
    sound: Cell<MuteDeafen>,
    /// Whether a camera is being sent, as last asked.
    pub camera_on: Cell<bool>,
    /// The screen being shared, as last asked.
    pub screen: RefCell<Option<Screen>>,
    /// The channel a moderator moved one to, if one did.
    moved_to: RefCell<Option<String>>,
    /// The host hearing the leave, once asked: the test sends it.
    heard_leave: RefCell<Option<oneshot::Sender<()>>>,
    changed: RefCell<Option<Box<dyn FnMut()>>>,
}

impl Fake {
    /// Joined muted, with no microphone, and nobody else in the call.
    pub fn new() -> Rc<Self> {
        let mut view = crate::call_test_views::call(&[]);
        view.me.muted = true;
        view.me.microphone = MicrophoneState::Missing;
        Rc::new(Self {
            view: RefCell::new(view),
            opens: RefCell::default(),
            left: Cell::new(false),
            left_quitting: Cell::new(false),
            sound: Cell::new(MuteDeafen::new(true, false, true)),
            camera_on: Cell::new(false),
            screen: RefCell::new(None),
            moved_to: RefCell::new(None),
            heard_leave: RefCell::new(None),
            changed: RefCell::new(None),
        })
    }

    /// The ids of the microphones asked to open and not yet finished.
    pub fn opening(&self) -> Vec<Option<String>> {
        self.opens.borrow().iter().map(|o| o.id.clone()).collect()
    }

    /// The oldest open asked finishes with `result`: the microphone is in
    /// the call if it opened, and the view says so.
    pub fn finish_open(&self, result: Result<(), DeviceProblem>) {
        let open = self.opens.borrow_mut().remove(0);
        let now = match (&result, self.opens.borrow().is_empty()) {
            (_, false) => MicrophoneState::Opening,
            (Ok(()), true) => MicrophoneState::Open,
            (Err(_), true) => MicrophoneState::Missing,
        };
        self.view.borrow_mut().me.microphone = now;
        let _ = open.finish.send(result);
        self.tell();
    }

    /// The host heard the leave asked of it.
    pub fn hear_leave(&self) {
        let heard = self.heard_leave.borrow_mut().take();
        if let Some(heard) = heard {
            let _ = heard.send(());
        }
    }

    /// The host's yes to a join, starting this; `started` says whether it
    /// was, and it is dropped with the answer if it was not.
    pub fn joined(self: &Rc<Self>, started: Rc<Cell<bool>>) -> Joined {
        let fake = self.clone();
        Box::new(move |bring: Bring| {
            started.set(true);
            if bring.microphone.is_some() {
                fake.view.borrow_mut().me.microphone = MicrophoneState::Open;
            }
            if let Some(before) = bring.muted_before_deafening {
                let s = fake.sound.get();
                fake.hear(MuteDeafen::new(s.muted(), s.deafened(), before));
            }
            Ok(fake as Rc<dyn InCall>)
        })
    }

    /// Joined muted and deafened as `options` asked, as the host admits.
    pub fn admit(&self, options: &JoinOptions) {
        let (muted, deafened) = (options.muted == Some(true), options.deafened == Some(true));
        self.hear(MuteDeafen::new(muted, deafened, muted));
    }

    /// Be muted and deafened as `sound` says.
    fn hear(&self, sound: MuteDeafen) {
        self.sound.set(sound);
        let mut view = self.view.borrow_mut();
        view.me.muted = sound.muted();
        view.me.deafened = sound.deafened();
        view.me.muted_before_deafening = sound.muted_before_deafening();
    }

    pub fn muted(&self) -> bool {
        self.view.borrow().me.muted
    }

    /// A moderator moves one to the channel `to` of the same group.
    pub fn move_to(&self, to: &str) {
        *self.moved_to.borrow_mut() = Some(to.to_owned());
        self.tell();
    }

    /// One's line to the host is down, or up again.
    pub fn line_down(&self, down: bool) {
        self.view.borrow_mut().line = if down { Line::Down } else { Line::Up };
        self.tell();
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
        let mut sound = self.sound.get();
        sound.set_muted(muted);
        self.hear(sound);
        self.tell();
    }

    fn set_deafened(&self, deafened: bool) {
        let mut sound = self.sound.get();
        sound.set_deafened(deafened);
        self.hear(sound);
        self.tell();
    }

    fn set_camera(&self, camera: Option<Camera>) {
        self.camera_on.set(camera.is_some());
    }

    fn set_screen(&self, screen: Option<Screen>) {
        self.view.borrow_mut().me.screen = match screen {
            Some(_) => CameraState::On,
            None => CameraState::Off,
        };
        *self.screen.borrow_mut() = screen;
        self.tell();
    }

    fn use_microphone(&self, id: Option<String>) -> Opening {
        let (finish, finished) = oneshot::channel();
        self.opens.borrow_mut().push(AskedOpen { id, finish });
        self.view.borrow_mut().me.microphone = MicrophoneState::Opening;
        self.tell();
        // Never finished (the call went): nothing to say.
        Box::pin(async move { finished.await.unwrap_or(Ok(())) })
    }

    fn dismiss(&self) {}

    fn leave(&self) -> Left {
        self.left.set(true);
        let (heard, hearing) = oneshot::channel();
        *self.heard_leave.borrow_mut() = Some(heard);
        Box::pin(async move {
            let _ = hearing.await;
        })
    }

    fn started_at(&self) -> jiff::Timestamp {
        jiff::Timestamp::from_second(1_700_000_000).expect("a time")
    }

    fn channel(&self) -> Option<String> {
        self.moved_to.borrow().clone()
    }

    fn leave_before_quitting(&self, _wait: Duration) {
        self.left_quitting.set(true);
    }

    fn call_id(&self) -> String {
        CALL_ID.to_owned()
    }
}

/// Dropped, it says so: what a fake answer holds, to see it let go.
pub struct DropFlag(pub Rc<Cell<bool>>);

impl Drop for DropFlag {
    fn drop(&mut self) {
        self.0.set(true);
    }
}
