//! A picture loaded: read, then decoded in its turn, a few at a time.
//!
//! A load holds one of [`AT_ONCE`] places for [`HOLDS`]: one that comes
//! slower than that lets another start beside it, up to [`MOST`], so that
//! slow hosts near sight keep nothing else from loading. How long a load
//! may take goes by the size of what it reads: a large picture on a slow
//! line still comes, a small one from a host that keeps it waiting does
//! not. Given up, a load lets go of what it read at once, even while it
//! waits for its turn to be decoded.

use std::collections::HashSet;
use std::time::{Duration, Instant};

use rinch::core::reactive::unowned;
use rinch::image::register_rgba;
use rinch::prelude::*;
use rinch::untracked;
use tokio::sync::oneshot;

use super::{Frame, Load, Pic, PicturesUi, pic_key};
use crate::social_accounts::on_engine;
use crate::social_media_decode::{Shape, drawn_in};
use crate::social_media_fetch::{SHOWN, Trouble, read};
use crate::social_media_turn::Turn;

/// How many pictures load at once while they come at a fair pace.
const AT_ONCE: usize = 4;

/// How long a load holds its place among [`AT_ONCE`].
const HOLDS: Duration = Duration::from_secs(10);

/// The most pictures loading at once, slow ones too.
const MOST: usize = 3 * AT_ONCE;

/// The least time a picture is given to come, whatever its size.
const LEAST: Duration = Duration::from_secs(60);

/// The slowest a picture may come past [`LEAST`], in bytes a second.
const SLOWEST: u64 = 16 * 1024;

impl PicturesUi {
    /// Whether one more may load: any shown full size; another only while
    /// there is room ([`has_room`]), or room is made by giving up those
    /// that are not of `near` any more.
    pub(super) fn room(self, shape: Shape, near: &HashSet<String>) -> bool {
        if shape == Shape::Full {
            return true;
        }
        let full = || {
            let now = Instant::now();
            self.change(|l| !has_room(l.loading.values().map(|load| load.since), now))
        };
        if full() {
            self.give_up(|key| !near.contains(key));
            return !full();
        }
        true
    }

    /// Load `frame`'s picture unless it is here or on its way; `false` when
    /// as many of `near` are loading as may be.
    pub(super) fn load(self, frame: &Frame, near: &HashSet<String>) -> bool {
        let (media, shape) = (frame.media.clone(), frame.shape);
        let key = pic_key(&media, shape);
        if untracked(|| self.pics.with(|pics| pics.contains_key(&key))) {
            return true;
        }
        if !self.room(shape, near) {
            return false;
        }
        let (id, mut wanted) = self.set_out(&key);
        let for_work = key.clone();
        let longest = longest(media.size);
        let started = on_engine(
            move |social| async move {
                let bytes = tokio::select! {
                    read = tokio::time::timeout(longest, read(&social, &media, SHOWN, &|_| {})) => {
                        read.unwrap_or(Err(Trouble::Failed))?
                    }
                    _ = &mut wanted => return Err(Trouble::Failed),
                };
                made(bytes, shape, for_work, &mut wanted).await
            },
            move |answer: Result<Result<(Pic, usize), Trouble>, String>| {
                self.loaded(key, id, answer.unwrap_or(Err(Trouble::Failed)));
            },
        );
        if !started {
            // Without the engine there is nothing to load with.
            self.change(|l| l.loading.clear());
            self.pics
                .update(|pics| pics.retain(|_, pic| *pic != Pic::Loading));
        }
        started
    }

    /// Note that the picture `key` is on its way: its load's id, and what
    /// says that it is given up. Once it no longer holds its place, what
    /// waits for one is looked at again.
    pub(super) fn set_out(self, key: &str) -> (u64, oneshot::Receiver<()>) {
        let (given_up, wanted) = oneshot::channel();
        let id = self.change(|l| {
            l.loads += 1;
            let load = Load {
                id: l.loads,
                came_back: l.came_back,
                since: Instant::now(),
                _given_up: given_up,
            };
            l.loading.insert(key.to_owned(), load);
            l.loads
        });
        self.pics.update(|pics| {
            pics.insert(key.to_owned(), Pic::Loading);
        });
        let holds = u32::try_from(HOLDS.as_millis()).unwrap_or(u32::MAX);
        unowned(|| set_timeout(holds, move || self.look_soon()));
        (id, wanted)
    }

    pub(super) fn loaded(self, key: String, id: u64, answer: Result<(Pic, usize), Trouble>) {
        // `None` when this load is no longer the one asked for.
        let set_out = self.change(|l| {
            let load = l.loading.get(&key).filter(|load| load.id == id);
            load.map(|load| load.came_back)
        });
        if set_out.is_none() && answer.is_err() {
            return;
        }
        let wanted = untracked(|| self.pics.with(|pics| pics.contains_key(&key)));
        let pic = match answer {
            Ok((pic, held)) => {
                self.change(|l| l.held.insert(key.clone(), held));
                pic
            }
            // An error comes only from the load still asked for (above).
            Err(trouble) => match set_out.and_then(|set_out| self.after(trouble, set_out)) {
                Some(trouble) => Pic::Not(trouble),
                None => {
                    // Asked for again, as if never asked for.
                    self.change(|l| l.loading.remove(&key));
                    self.pics.update(|pics| {
                        pics.remove(&key);
                    });
                    self.look_soon();
                    return;
                }
            },
        };
        self.change(|l| l.loading.remove(&key));
        if wanted {
            self.pics.update(|pics| {
                pics.insert(key, pic);
            });
        } else {
            // Let go of while it loaded.
            self.drop_pics(|k| k == key);
        }
        self.look_soon();
    }
}

/// `bytes` drawn as `shape` and registered as `key`, with how many bytes
/// its pixels hold, once a turn to decode comes. Given up while it waits
/// (`wanted` ends), the bytes go at once.
pub(super) async fn made(
    bytes: Vec<u8>,
    shape: Shape,
    key: String,
    wanted: &mut oneshot::Receiver<()>,
) -> Result<(Pic, usize), Trouble> {
    let turn = tokio::select! {
        biased;
        _ = wanted => return Err(Trouble::Failed),
        turn = Turn::soon() => turn,
    };
    let made = tokio::task::spawn_blocking(move || {
        let made = drawn_in(turn, &bytes, shape)?;
        drop(bytes);
        let (width, height) = made.pixels.dimensions();
        let pixels = made.pixels.into_raw();
        let held = pixels.len();
        let src = register_rgba(&key, width, height, pixels).ok()?;
        let small = made.small;
        let pic = Pic::Ready {
            src,
            small,
            width,
            height,
        };
        Some((pic, held))
    });
    // A decoder that gives up on damaged bytes by stopping.
    made.await.ok().flatten().ok_or(Trouble::Bad)
}

/// Whether one more may load beside those that set out at `started`: fewer
/// than [`AT_ONCE`] of them hold their place still, and fewer than
/// [`MOST`] load in all.
pub(super) fn has_room(started: impl Iterator<Item = Instant>, now: Instant) -> bool {
    let (mut all, mut holding) = (0, 0);
    for since in started {
        all += 1;
        if now.saturating_duration_since(since) < HOLDS {
            holding += 1;
        }
    }
    holding < AT_ONCE && all < MOST
}

/// The longest a picture of `size` bytes (as its message says) may take to
/// come; one of no size said is given what the largest shown may take.
pub(super) fn longest(size: Option<u64>) -> Duration {
    let size = size.unwrap_or(SHOWN).min(SHOWN);
    LEAST + Duration::from_secs(size / SLOWEST)
}
