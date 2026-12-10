//! A camera or screen share the test draws (`Camera::drawn`,
//! `Screen::drawn`), fed from a thread of its own as a device is, and what
//! arrives of it on the far side.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use postrinch_calls::Camera;
use rinch_rtc::media::{LocalTrack, RemoteTrack, VideoSourceOptions, VideoSourceWriter};

/// The drawn pictures' size: small, so encoding costs the test little.
pub const WIDTH: u32 = 320;
pub const HEIGHT: u32 = 240;

/// The colour every drawn picture is filled with, apart from a bar that
/// moves across it, so each frame differs from the last.
const FILL: [u8; 3] = [200, 40, 60];

/// A drawn camera's feed: frames go in until the camera's track ends or
/// this is dropped.
pub struct Feed {
    writer: VideoSourceWriter,
    feeding: Arc<AtomicBool>,
    taken: Arc<AtomicU64>,
}

impl Feed {
    /// Whether the camera's track has ended: nothing holds it any more,
    /// so it takes no frames, and a device behind it would be released.
    /// rinch-rtc lets go of the track's views and senders before it marks
    /// the track ended, so once this is true [`taken`](Self::taken) can
    /// grow no more.
    pub fn released(&self) -> bool {
        self.writer.is_ended()
    }

    /// Frames the camera's track has taken so far, to show and to encode.
    ///
    /// Counted where the track shows them, on a view of its own: rinch-rtc
    /// shows each new frame and then, in the same step, encodes it for the
    /// connections sending it, and it lets go of both at once when the
    /// track stops. Its own count (`video_frames_taken`) is not that: its
    /// encoder thread checks for the stop only before it sleeps, so a frame
    /// pushed before the stop can be counted up to a frame's time after it,
    /// though it then goes to no view and no connection.
    pub fn taken(&self) -> u64 {
        self.taken.load(Ordering::SeqCst)
    }
}

impl Drop for Feed {
    fn drop(&mut self) {
        self.feeding.store(false, Ordering::SeqCst);
    }
}

/// The drawn pictures' size and rate.
pub fn options() -> VideoSourceOptions {
    VideoSourceOptions {
        width: WIDTH,
        height: HEIGHT,
        fps: 30,
    }
}

/// A drawn camera at [`WIDTH`]×[`HEIGHT`], 30 frames a second, fed.
pub fn camera() -> (Camera, Feed) {
    let (camera, writer) = Camera::drawn(options()).expect("a drawn camera");
    let feed = feed(camera.track(), writer);
    (camera, feed)
}

/// Feed `track` through `writer` from a thread of its own, counting what
/// it takes.
pub fn feed(track: &LocalTrack, writer: VideoSourceWriter) -> Feed {
    let taken = Arc::new(AtomicU64::new(0));
    let count = taken.clone();
    rinch_rtc::testing::add_self_view(
        track,
        Arc::new(move |_: &[u8], _, _| {
            count.fetch_add(1, Ordering::SeqCst);
        }),
    );
    let feeding = Arc::new(AtomicBool::new(true));
    let (into, still) = (writer.clone(), feeding.clone());
    std::thread::spawn(move || {
        let mut frame = vec![0u8; (WIDTH * HEIGHT * 4) as usize];
        let mut n = 0u32;
        while still.load(Ordering::SeqCst) && !into.is_ended() {
            draw(&mut frame, n);
            into.push_rgba(&frame, WIDTH, HEIGHT);
            n = n.wrapping_add(1);
            std::thread::sleep(Duration::from_millis(33));
        }
    });
    Feed {
        writer,
        feeding,
        taken,
    }
}

/// Picture `n`: [`FILL`], with a white bar 8 pixels wide at a place of
/// its own.
fn draw(frame: &mut [u8], n: u32) {
    let bar = (n * 8) % WIDTH;
    for (i, px) in frame.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let x = i as u32 % WIDTH;
        let [r, g, b] = if (bar..bar + 8).contains(&x) {
            [255, 255, 255]
        } else {
            FILL
        };
        *px = [r, g, b, 255];
    }
}

/// What has arrived of a remote camera: decoded frames, counted, and the
/// last one's size and colour.
#[derive(Clone, Default)]
pub struct Seen(Arc<Inner>);

#[derive(Default)]
struct Inner {
    frames: AtomicU64,
    last: Mutex<Option<(u32, u32, [u8; 3])>>,
}

impl Seen {
    /// Count what `track` decodes from now on.
    pub fn watch(track: &RemoteTrack) -> Self {
        let seen = Self::default();
        let into = seen.0.clone();
        track.on_frame(move |rgba, w, h| {
            into.frames.fetch_add(1, Ordering::SeqCst);
            let mut last = into.last.lock().unwrap_or_else(PoisonError::into_inner);
            *last = Some((w, h, median(rgba)));
        });
        seen
    }

    pub fn frames(&self) -> u64 {
        self.0.frames.load(Ordering::SeqCst)
    }

    /// Whether the last frame is a drawn picture: its size, and mostly
    /// its fill (within what lossy coding and colour conversion change).
    pub fn looks_drawn(&self) -> bool {
        let last = *self.0.last.lock().unwrap_or_else(PoisonError::into_inner);
        last.is_some_and(|(w, h, rgb)| {
            (w, h) == (WIDTH, HEIGHT)
                && rgb
                    .iter()
                    .zip(FILL)
                    .all(|(got, want)| got.abs_diff(want) <= 24)
        })
    }
}

/// The median of each channel of an RGBA picture: its fill, the bar
/// being too narrow to move it.
fn median(rgba: &[u8]) -> [u8; 3] {
    let mut out = [0u8; 3];
    for (c, o) in out.iter_mut().enumerate() {
        let mut values: Vec<u8> = rgba.as_chunks::<4>().0.iter().map(|px| px[c]).collect();
        if values.is_empty() {
            continue;
        }
        let mid = values.len() / 2;
        *o = *values.select_nth_unstable(mid).1;
    }
    out
}
