//! The pictures of the messages in sight, loaded as they come near it and
//! drawn at the size they show. Each box says what it shows and where it
//! is ([`PicturesUi::shows`]); a scroll or a layout looks at which are
//! within a screen of their list's edges, and loads those, a few at a
//! time, the nearest first. Their pixels are held to [`BUDGET`]: past it
//! the pictures farthest from sight go, and load again from the cache when
//! scrolled to.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::time::Duration;

use postrinch_store::social_account_key;
use rinch::core::reactive::{on_cleanup, unowned};
use rinch::image::{register_rgba, unregister_rgba};
use rinch::prelude::*;
use rinch::{Effect, untracked};
use tokio::sync::oneshot;

use crate::social_accounts::on_engine;
use crate::social_media::Media;
use crate::social_media_decode::{Shape, drawn};
use crate::social_media_fetch::{SHOWN, Trouble, read};

/// How many pictures load at once.
const AT_ONCE: usize = 4;

/// The longest one picture may take to come: its host may be slow on
/// purpose.
const LONGEST: Duration = Duration::from_secs(5 * 60);

/// The most bytes of pixels held for the boxes of lists.
const BUDGET: usize = 192 * 1024 * 1024;

/// How long after a scroll the boxes are looked at, in milliseconds: a
/// list flung past is not loaded.
const LOOK_AFTER: u32 = 80;

/// How a picture stands.
#[derive(Debug, Clone, PartialEq)]
pub enum Pic {
    Loading,
    Ready {
        src: String,
        /// Drawn at its own size, as it is smaller than its box.
        small: bool,
        width: u32,
        height: u32,
    },
    Not(Trouble),
}

/// A box showing a picture.
#[derive(Clone)]
struct Frame {
    media: Media,
    shape: Shape,
    node: NodeHandle,
    /// Not near sight yet since it was made: what kept its picture from
    /// it last time may have passed.
    fresh: bool,
}

thread_local! {
    /// The boxes there are. Elements stay on the window's thread, so these
    /// are not in its state.
    static FRAMES: RefCell<HashMap<u64, Frame>> = RefCell::default();
    static NEXT: Cell<u64> = const { Cell::new(0) };
}

/// A picture on its way. Dropped, it is given up.
struct Load {
    id: u64,
    /// [`Loader::came_back`] as it set out.
    came_back: u64,
    _given_up: oneshot::Sender<()>,
}

/// What is loaded and loading.
#[derive(Default)]
struct Loader {
    loading: HashMap<String, Load>,
    loads: u64,
    /// The bytes of pixels of each registered picture.
    held: HashMap<String, usize>,
    looking: bool,
    /// How many times a provider has come back (`social_pictures_again.rs`).
    came_back: u64,
    /// Whether any account is connected to a provider: this computer is
    /// online (`social_pictures_again.rs`).
    online: bool,
}

/// The pictures' part of the window's state.
#[derive(Clone, Copy)]
pub struct PicturesUi {
    /// How each picture stands, by [`pic_key`].
    pub pics: Signal<HashMap<String, Pic>>,
    loader: Signal<Loader>,
}

/// The key of `media` drawn as `shape`.
pub fn pic_key(media: &Media, shape: Shape) -> String {
    format!("{}|{shape:?}", media.key)
}

impl PicturesUi {
    pub fn new() -> Self {
        Self {
            pics: Signal::new(HashMap::new()),
            loader: Signal::new(Loader::default()),
        }
    }

    /// `node` shows `media` as `shape`, until it is no longer there.
    /// Called as it is made.
    pub fn shows(self, media: Media, shape: Shape, node: NodeHandle) {
        let bounds = node.bounds_signal();
        let id = NEXT.replace(NEXT.get() + 1);
        let frame = Frame {
            media,
            shape,
            node,
            fresh: true,
        };
        FRAMES.with_borrow_mut(|frames| frames.insert(id, frame));
        on_cleanup(move || {
            FRAMES.with_borrow_mut(|frames| frames.remove(&id));
        });
        // Where it is, is known once it is laid out.
        Effect::new(move || {
            bounds.get();
            untracked(|| self.look_soon());
        });
    }

    /// Look at what is in sight, once this moment's scrolling and drawing
    /// is over.
    pub fn look_soon(self) {
        if self.change(|l| std::mem::replace(&mut l.looking, true)) {
            return;
        }
        // Not the timer of the row or box that asks: it may go first.
        unowned(|| {
            set_timeout(LOOK_AFTER, move || {
                self.change(|l| l.looking = false);
                self.look();
            });
        });
    }

    /// Let go of every picture of the account `actor`, which is removed.
    pub fn forget(self, actor: &str) {
        let of = format!("{}|", social_account_key(actor));
        self.give_up(|key| key.starts_with(&of));
        self.drop_pics(|key| key.starts_with(&of));
    }

    /// Drop the full-size pictures: they are shown one at a time.
    pub fn close_full(self) {
        let full = format!("|{:?}", Shape::Full);
        self.give_up(|key| key.ends_with(&full));
        self.drop_pics(|key| key.ends_with(&full));
    }

    fn look(self) {
        let frames: Vec<(u64, Frame)> =
            FRAMES.with_borrow(|frames| frames.iter().map(|(id, f)| (*id, f.clone())).collect());
        let mut near: Vec<(f32, Frame)> = Vec::new();
        let mut far: Vec<(f32, String)> = Vec::new();
        let mut kept: HashSet<String> = HashSet::new();
        let mut come: Vec<u64> = Vec::new();
        for (id, frame) in frames {
            let key = pic_key(&frame.media, frame.shape);
            match distance(&frame) {
                Some(away) if away <= 1.0 => {
                    if frame.fresh {
                        come.push(id);
                        self.forget_passing(&key);
                    }
                    kept.insert(key);
                    near.push((away, frame));
                }
                Some(away) => far.push((away, key)),
                None => {}
            }
        }
        FRAMES.with_borrow_mut(|frames| {
            for id in come {
                if let Some(frame) = frames.get_mut(&id) {
                    frame.fresh = false;
                }
            }
        });
        self.make_room(&kept, far);
        // The one shown full size is over them all.
        let order = |f: &(f32, Frame)| (f.1.shape != Shape::Full, f.0);
        near.sort_by(|a, b| {
            let (a, b) = (order(a), order(b));
            a.0.cmp(&b.0).then(a.1.total_cmp(&b.1))
        });
        for (_, frame) in near {
            if !self.load(&frame, &kept) {
                break;
            }
        }
    }

    /// Give up the loads that `which` names, as if never asked for.
    fn give_up(self, which: impl Fn(&str) -> bool) {
        let given: HashSet<String> = self.change(|l| {
            let given = l.loading.extract_if(|key, _| which(key));
            given.map(|(key, _)| key).collect()
        });
        if !given.is_empty() {
            self.pics
                .update(|pics| pics.retain(|key, _| !given.contains(key)));
        }
    }

    /// Whether one more may load: past [`AT_ONCE`] only the one shown full
    /// size, or in place of those that are not of `near` any more.
    fn room(self, shape: Shape, near: &HashSet<String>) -> bool {
        let full = || self.change(|l| l.loading.len() >= AT_ONCE);
        if shape != Shape::Full && full() {
            self.give_up(|key| !near.contains(key));
            return !full();
        }
        true
    }

    /// Let go of what is past the budget: the pictures no box shows, then
    /// those farthest from sight.
    fn make_room(self, kept: &HashSet<String>, mut far: Vec<(f32, String)>) {
        let over = self.change(|l| {
            let total: usize = l.held.values().sum();
            total.saturating_sub(BUDGET)
        });
        if over == 0 {
            return;
        }
        far.retain(|(_, key)| !kept.contains(key));
        far.sort_by(|a, b| b.0.total_cmp(&a.0));
        let shown: HashSet<&String> = far.iter().map(|(_, key)| key).collect();
        let full = format!("|{:?}", Shape::Full);
        let going = self.change(|l| {
            let unseen = l
                .held
                .keys()
                .filter(|k| !kept.contains(*k) && !shown.contains(k) && !k.ends_with(&full));
            let mut freed = 0;
            let mut going = HashSet::new();
            for key in unseen.chain(far.iter().map(|(_, key)| key)) {
                if freed >= over {
                    break;
                }
                if let Some(bytes) = l.held.get(key)
                    && going.insert(key.clone())
                {
                    freed += bytes;
                }
            }
            going
        });
        self.drop_pics(|key| going.contains(key));
    }

    fn drop_pics(self, which: impl Fn(&str) -> bool) {
        let going: Vec<String> = self.change(|l| {
            let going: Vec<_> = l.held.keys().filter(|k| which(k)).cloned().collect();
            for key in &going {
                l.held.remove(key);
            }
            going
        });
        // The boxes first, so that none draws a picture that is gone.
        self.pics.update(|pics| pics.retain(|key, _| !which(key)));
        for key in going {
            unregister_rgba(&key);
        }
    }

    /// Load `frame`'s picture unless it is here or on its way; `false` when
    /// as many of `near` are loading as may be.
    fn load(self, frame: &Frame, near: &HashSet<String>) -> bool {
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
        let started = on_engine(
            move |social| async move {
                let bytes = tokio::select! {
                    read = tokio::time::timeout(LONGEST, read(&social, &media, SHOWN, &|_| {})) => {
                        read.unwrap_or(Err(Trouble::Failed))?
                    }
                    _ = &mut wanted => return Err(Trouble::Failed),
                };
                let made = tokio::task::spawn_blocking(move || {
                    let made = drawn(&bytes, shape)?;
                    let (width, height) = made.pixels.dimensions();
                    let pixels = made.pixels.into_raw();
                    let held = pixels.len();
                    let src = register_rgba(&for_work, width, height, pixels).ok()?;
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
    /// says that it is given up.
    fn set_out(self, key: &str) -> (u64, oneshot::Receiver<()>) {
        let (given_up, wanted) = oneshot::channel();
        let id = self.change(|l| {
            l.loads += 1;
            let load = Load {
                id: l.loads,
                came_back: l.came_back,
                _given_up: given_up,
            };
            l.loading.insert(key.to_owned(), load);
            l.loads
        });
        self.pics.update(|pics| {
            pics.insert(key.to_owned(), Pic::Loading);
        });
        (id, wanted)
    }

    fn loaded(self, key: String, id: u64, answer: Result<(Pic, usize), Trouble>) {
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

    /// Change the loader, which nothing drawn depends on.
    fn change<T>(self, change: impl FnOnce(&mut Loader) -> T) -> T {
        untracked(|| {
            let mut out = None;
            self.loader.update(|l| out = Some(change(l)));
            out.expect("changed")
        })
    }
}

#[path = "social_pictures_again.rs"]
mod again;

#[cfg(test)]
#[path = "social_pictures_tests.rs"]
mod tests;

/// Whether the [`pic_key`] `key` is of `media`, in whatever shape.
fn of_media(key: &str, media: &Media) -> bool {
    key.strip_prefix(&media.key)
        .is_some_and(|rest| rest.starts_with('|') && !rest[1..].contains('|'))
}

/// How far `frame` is from sight, in heights of the list it is in: 0 in
/// sight, 1 a whole list's height past its edge. `None` before it is laid
/// out.
fn distance(frame: &Frame) -> Option<f32> {
    if frame.shape == Shape::Full {
        return Some(0.0);
    }
    let this = frame.node.bounding_rect()?;
    if this.width <= 0.0 {
        return None;
    }
    let list = list_of(&frame.node)?.bounding_rect()?;
    if list.height <= 0.0 {
        return None;
    }
    let over = list.y - (this.y + this.height);
    let under = this.y - (list.y + list.height);
    Some(over.max(under).max(0.0) / list.height)
}

/// The list `node` scrolls in.
fn list_of(node: &NodeHandle) -> Option<NodeHandle> {
    let mut at = node.parent_node()?;
    loop {
        let class = at.get_attribute("class").unwrap_or_default();
        if class
            .split(' ')
            .any(|c| crate::ui::social_message::LISTS.contains(&c))
        {
            return Some(at);
        }
        at = at.parent_node()?;
    }
}
