//! What the process plays, as a speaker would: rinch-rtc's mixed remote
//! audio, captured in place of an output device
//! (`rinch_rtc::testing::capture_audio_output`).
//!
//! The mix is the whole process's: every participant of a test plays into
//! it. A test that asks whether one participant plays another has the
//! rest send silence (muted, or deafened, which mutes).

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use crate::harness::{WAIT, pump};

/// How much of the latest sound a level is taken over.
const WINDOW: Duration = Duration::from_millis(500);
/// 48 kHz stereo.
const SAMPLES_PER_MS: usize = 96;
/// Root-mean-square levels: a fake voice plays at about 0.01 to 0.03
/// once its microphone's processing and the codec have had it, and
/// silence decodes to nothing.
const LOUD: f32 = 0.004;
const QUIET: f32 = 0.001;

pub struct Played(Arc<Mutex<Vec<f32>>>);

impl Played {
    /// Capture what plays, from before anything does: right after
    /// [`crate::harness::init`], which puts the output back to none.
    pub fn capture() -> Self {
        Self(rinch_rtc::testing::capture_audio_output())
    }

    /// The level of the latest [`WINDOW`] played; `None` until that much
    /// has been.
    fn level(&self) -> Option<f32> {
        let want = WINDOW.as_millis() as usize * SAMPLES_PER_MS;
        let mut played = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if played.len() < want {
            return None;
        }
        let old = played.len() - want;
        played.drain(..old);
        let power = played.iter().map(|s| s * s).sum::<f32>() / want as f32;
        Some(power.sqrt())
    }

    /// Pump until something is heard playing, failing after [`WAIT`].
    #[track_caller]
    pub fn until_heard(&self, what: &str) {
        self.until(what, |level| level > LOUD, || {});
    }

    /// Pump until nothing has played for a [`WINDOW`], doing `meanwhile`
    /// each time round, failing after [`WAIT`].
    #[track_caller]
    pub fn until_silent(&self, what: &str, meanwhile: impl FnMut()) {
        self.until(what, |level| level < QUIET, meanwhile);
    }

    /// Pump for `time`, failing if anything plays in it.
    #[track_caller]
    pub fn stays_silent(&self, what: &str, time: Duration) {
        let start = Instant::now();
        while start.elapsed() < time {
            pump();
            if let Some(level) = self.level() {
                assert!(level < QUIET, "{what}: {level} played");
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[track_caller]
    fn until(&self, what: &str, done: impl Fn(f32) -> bool, mut meanwhile: impl FnMut()) {
        let start = Instant::now();
        let mut last = None;
        loop {
            pump();
            meanwhile();
            last = self.level().or(last);
            if last.is_some_and(&done) {
                return;
            }
            assert!(
                start.elapsed() < WAIT,
                "gave up after {WAIT:?} waiting for {what} (level {last:?})"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}
