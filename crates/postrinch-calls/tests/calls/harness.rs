//! The window's thread, stood in for: rinch's main-thread runtime run by
//! the test thread, as rinch-rtc's own tests do, with sync's tokio
//! runtime beside it for the call's sockets.
//!
//! - The registration, the dispatcher and its queue are process-wide, and
//!   rinch-rtc's peers deliver their callbacks to the thread that made
//!   them, through that one queue: tests take turns ([`init`] returns the
//!   turn, held for the whole test).
//! - Every peer offers the video codec the test program is for
//!   ([`crate::VIDEO_CODEC`]): VP8 first, as an app does, in `calls`, and
//!   H.264 alone in `calls_h264` (`rinch_rtc::testing::h264_only`, which
//!   is process-wide, hence a program of its own).
//! - Every peer binds to loopback (`rinch_rtc::testing::set_bind_addrs`),
//!   and the devices are rinch-rtc's fakes: a microphone per participant,
//!   each hearing a voice-loud tone of its own, and one speaker. No device of the machine is
//!   opened, so the tests run headless.

use std::future::Future;
use std::pin::pin;
use std::sync::{Mutex, MutexGuard, Once, PoisonError};
use std::task::{Context, Poll, Waker};
use std::time::{Duration, Instant};

use postrinch_calls::Microphone;

/// The longest a test waits for one thing: a connection, a resume, a
/// state crossing the provider. Generous for a loaded machine, and
/// bounded, so a hang fails with what it waited for.
pub const WAIT: Duration = Duration::from_secs(45);

/// The fake microphones: each participant has its own, hearing its own
/// voice (see [`tone`]).
pub const MICS: [&str; 3] = ["test-mic-0", "test-mic-1", "test-mic-2"];

type Job = Box<dyn FnOnce() + Send>;

static QUEUE: Mutex<Vec<Job>> = Mutex::new(Vec::new());

fn dispatch(job: Job) {
    QUEUE
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(job);
}

/// A test's turn at the main thread, with its tokio runtime.
#[must_use = "hold it for the whole test: every test pumps the same queue"]
pub struct Main {
    /// Sync's runtime, for the provider and the call's sockets.
    pub rt: tokio::runtime::Runtime,
    _turn: MutexGuard<'static, ()>,
}

impl Main {
    /// Run `future` on sync's runtime, failing after [`WAIT`].
    #[track_caller]
    pub fn run<T>(&self, future: impl Future<Output = T>) -> T {
        self.rt
            .block_on(async { tokio::time::timeout(WAIT, future).await })
            .unwrap_or_else(|_| panic!("gave up after {WAIT:?} waiting on the runtime"))
    }
}

/// Make this thread the window's thread for as long as the turn is held.
pub fn init() -> Main {
    static TURN: Mutex<()> = Mutex::new(());
    static SETUP: Once = Once::new();
    let turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    SETUP.call_once(|| {
        rinch_core::register_main_thread();
        rinch_core::set_cross_thread_dispatcher(dispatch);
    });
    rinch_core::mark_host_thread();
    // What an earlier test may have changed about new peers and devices.
    rinch_rtc::testing::clear_overrides();
    rinch_rtc::testing::reset_devices();
    fake_devices();
    rinch_rtc::testing::set_bind_addrs(&["127.0.0.1:0"]);
    // Set before any of the test's peers exists, the same in every test of
    // a program: `clear_overrides` leaves it as it is.
    rinch_rtc::testing::h264_only(crate::VIDEO_CODEC == "H264");
    // What an earlier test left queued is for peers that are gone.
    let stale: Vec<Job> = QUEUE
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .drain(..)
        .collect();
    drop(stale);
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .expect("a runtime");
    Main { rt, _turn: turn }
}

/// The fake devices of the test that holds the turn.
pub static DEVICES: Mutex<Option<rinch_rtc::testing::FakeDevices>> = Mutex::new(None);

/// Fresh fake devices: the microphones, each hearing a voice-loud tone
/// of its own, and a speaker.
fn fake_devices() {
    let devices = rinch_rtc::testing::fake_devices();
    let mut kept = DEVICES.lock().unwrap_or_else(PoisonError::into_inner);
    let devices = kept.insert(devices);
    devices.add_audio_output("test-speaker");
    for (voice, name) in MICS.iter().enumerate() {
        devices.add_audio_input(name);
        let mut t = 0u64;
        devices.set_input_signal(name, move |samples| {
            for s in samples.iter_mut() {
                t += 1;
                *s = tone(voice, t);
            }
        });
    }
}

/// Sample `t` (at 48 kHz) of voice `voice`: a tone of its own pitch,
/// wavering a little as a voice does, loud enough for voice detection.
/// The voices differ, so that one participant's echo canceller, hearing
/// the others played, never takes its own microphone for their echo.
pub fn tone(voice: usize, t: u64) -> f32 {
    const STEP: [f32; 4] = [0.075, 0.056, 0.093, 0.064];
    let wobble = 1.0 + 0.3 * (t as f32 * 0.0031).sin();
    0.4 * wobble * (t as f32 * STEP[voice % STEP.len()]).sin()
}

/// Run what is queued for the main thread.
pub fn pump() {
    loop {
        let jobs: Vec<Job> = QUEUE
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .drain(..)
            .collect();
        if jobs.is_empty() {
            return;
        }
        for job in jobs {
            job();
        }
    }
}

/// Pump until `done` holds, failing after [`WAIT`] with `what`.
#[track_caller]
pub fn until(what: &str, mut done: impl FnMut() -> bool) {
    let start = Instant::now();
    loop {
        pump();
        if done() {
            return;
        }
        assert!(
            start.elapsed() < WAIT,
            "gave up after {WAIT:?} waiting for {what}"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Pump for `time`, whatever happens.
pub fn pump_for(time: Duration) {
    let start = Instant::now();
    while start.elapsed() < time {
        pump();
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Poll `future` on this thread, pumping, until it is done.
#[track_caller]
pub fn drive<T>(future: impl Future<Output = T>) -> T {
    let mut future = pin!(future);
    let mut cx = Context::from_waker(Waker::noop());
    let start = Instant::now();
    loop {
        pump();
        if let Poll::Ready(v) = future.as_mut().poll(&mut cx) {
            return v;
        }
        assert!(
            start.elapsed() < WAIT,
            "a main-thread future took over {WAIT:?}"
        );
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Participant `who`'s fake microphone, opened as a call opens one.
pub fn mic(who: usize) -> Microphone {
    drive(Microphone::open(Some(MICS[who]))).expect("the fake microphone opens")
}
