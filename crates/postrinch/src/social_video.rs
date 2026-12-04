//! A video of a message played in place, on the person's click and no
//! other way (docs/ofscp.md, "Media"; design/mockups/ofscp-media.html).
//!
//! Play downloads the video through the media cache, which checks it
//! against its message's hash, and keeps a read-only copy as Open does;
//! then checks the library and loads it, and only then is the player made,
//! from that copy (`video_player`). One plays at a time: Play on another
//! takes the first one's player away.
//!
//! A video plays in one box, its [`Spot`]: the same message can show in the
//! stream and in its thread beside it, and the same file in two messages,
//! and only the box clicked plays. A
//! box is drawn again whenever its message changes (a reaction, a reply);
//! the new box takes over, and its player goes on from where the old one
//! was. The video stops when no box of its spot is left.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use rinch::prelude::*;
use rinch::untracked;

use crate::actions::commands;
use crate::off_window::{off_thread, off_window};
use crate::social_accounts::on_engine;
use crate::social_media::Media;
use crate::social_media_fetch::{Trouble, read};
use crate::state::State;
use crate::video_library::{self, Library};

/// Where a video shows: its [`Media::key`], in the message `message` of
/// `place`, in the stream or in a thread.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Spot {
    pub key: String,
    pub place: String,
    pub message: String,
    pub in_thread: bool,
}

impl Spot {
    /// Where `media`, a file a provider has, shows: in a thread's panel
    /// when `in_thread`, else in a stream. `None` for one still to be
    /// uploaded, which does not play.
    pub fn of(media: &Media, in_thread: bool) -> Option<Self> {
        let posted = media.posted()?;
        Some(Self {
            key: media.key.clone(),
            place: posted.place.clone(),
            message: posted.message.clone(),
            in_thread,
        })
    }
}

/// The video playing, or on its way to.
#[derive(Debug, Clone, PartialEq)]
pub struct Playing {
    pub spot: Spot,
    /// Which click on Play this is: what an earlier one finds out late is
    /// not this one's.
    pub attempt: u64,
    pub stage: Stage,
}

/// Where the playing video's player was: seconds in, and whether paused.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Resume {
    pub at: f64,
    pub paused: bool,
}

static ATTEMPTS: AtomicU64 = AtomicU64::new(0);

/// How it stands.
#[derive(Debug, Clone, PartialEq)]
pub enum Stage {
    /// This many bytes of it are here.
    Downloading(u64),
    /// The player has this file, absolute.
    Playing(String),
    /// It cannot be played, for this reason.
    Not(String),
}

/// Video's part of the window's state.
#[derive(Clone, Copy)]
pub struct VideoUi {
    /// The library it plays with.
    pub library: Signal<Library>,
    pub playing: Signal<Option<Playing>>,
    /// How many boxes of each spot are drawn. Read untracked: nothing
    /// redraws when it changes.
    boxes: Signal<HashMap<Spot, usize>>,
    /// Where the playing video's player last was. Read untracked.
    was: Signal<Option<Resume>>,
}

impl VideoUi {
    pub fn new() -> Self {
        Self {
            library: Signal::new(Library::Preparing),
            playing: Signal::new(None),
            boxes: Signal::new(HashMap::new()),
            was: Signal::new(None),
        }
    }

    /// Unpack the library, off the window's thread. Called once, at start.
    pub fn prepare(self) {
        let library = self.library;
        off_thread("video-library", video_library::prepare, move |done| {
            let done = done.unwrap_or_else(Library::Missing);
            library.update_send(move |l| *l = done);
        });
    }

    /// The video playing at `spot`, if one does.
    pub fn at(self, spot: &Spot) -> Option<Playing> {
        self.playing
            .with(|p| p.as_ref().filter(|p| &p.spot == spot).cloned())
    }

    /// Which attempt plays at `spot`, if one does.
    pub fn attempt(self, spot: &Spot) -> Option<u64> {
        untracked(|| {
            self.playing
                .with(|p| p.as_ref().filter(|p| &p.spot == spot).map(|p| p.attempt))
        })
    }

    /// Put `stage` for `attempt`, if it is still the one playing.
    fn set(self, attempt: u64, stage: Stage) {
        self.playing.update(|p| {
            if let Some(p) = p.as_mut().filter(|p| p.attempt == attempt) {
                p.stage = stage;
            }
        });
    }

    /// Stop whatever plays: its player goes.
    pub fn stop(self) {
        self.was.set(None);
        self.playing.set(None);
    }

    /// A box of `spot` is drawn.
    pub fn drawn(self, spot: Spot) {
        self.boxes.update(|b| *b.entry(spot).or_default() += 1);
    }

    /// A box of `spot` is gone. Once the moment is over, if no box of that
    /// spot was drawn in its place, a video playing there stops.
    pub fn gone(self, spot: Spot) {
        if self.forget(&spot) {
            set_timeout(0, move || self.settle(&spot));
        }
    }

    /// One box of `spot` fewer; whether none is left.
    fn forget(self, spot: &Spot) -> bool {
        let mut left = 0;
        self.boxes.update(|boxes| {
            left = boxes.get(spot).map_or(0, |n| n.saturating_sub(1));
            if left == 0 {
                boxes.remove(spot);
            } else {
                boxes.insert(spot.clone(), left);
            }
        });
        left == 0
    }

    /// After a box of `spot` went: stop the video playing there, unless a
    /// box of it was drawn in its place.
    fn settle(self, spot: &Spot) {
        let drawn_again = untracked(|| self.boxes.with(|b| b.contains_key(spot)));
        if !drawn_again && self.attempt(spot).is_some() {
            self.stop();
        }
    }

    /// Where a player of `attempt` is to start: where the last one was,
    /// when this attempt's box was drawn again while it played.
    pub fn resume(self, attempt: u64) -> Option<Resume> {
        untracked(|| {
            let current = self.playing.with(|p| p.as_ref().map(|p| p.attempt));
            self.was.get().filter(|_| current == Some(attempt))
        })
    }

    /// A callback for the player of `attempt` to say where it is.
    pub fn heard(self, attempt: u64) -> Rc<dyn Fn(Resume)> {
        Rc::new(move |now: Resume| {
            let current = untracked(|| self.playing.with(|p| p.as_ref().map(|p| p.attempt)));
            if current == Some(attempt) {
                self.was.set(Some(now));
            }
        })
    }

    /// A callback for the player of `attempt` to say why it cannot play:
    /// heard after the moment it is said in, as it takes the player away.
    pub fn failed(self, attempt: u64) -> Rc<dyn Fn(String)> {
        Rc::new(move |why: String| {
            set_timeout(0, move || self.set(attempt, Stage::Not(why)));
        })
    }
}

impl State {
    /// Play `media` in its box at `spot`: download it, and make its player
    /// once it is here and the library is loaded.
    pub fn play_video(self, media: &Media, spot: Spot) {
        let video = self.social.video;
        let Some(ready) = untracked(|| video.library.with(|l| l.ready().cloned())) else {
            return;
        };
        let Some(posted) = media.posted().cloned() else {
            return;
        };
        let attempt = ATTEMPTS.fetch_add(1, Relaxed) + 1;
        video.was.set(None);
        video.playing.set(Some(Playing {
            spot,
            attempt,
            stage: Stage::Downloading(0),
        }));
        let step = media.size.unwrap_or(0) / 100;
        let at = AtomicU64::new(0);
        let told = move |here: u64| {
            if here - at.load(Relaxed).min(here) >= step.max(64 * 1024) {
                at.store(here, Relaxed);
                video.playing.update_send(move |p| {
                    if let Some(p) = p.as_mut().filter(|p| p.attempt == attempt)
                        && matches!(p.stage, Stage::Downloading(_))
                    {
                        p.stage = Stage::Downloading(here);
                    }
                });
            }
        };
        let fetched = media.clone();
        let (name, account) = (media.name.clone(), media.account.clone());
        let started = on_engine(
            move |social| async move { read(&social, &fetched, u64::MAX, &told).await },
            move |answer| {
                let bytes = match answer.unwrap_or(Err(Trouble::Failed)) {
                    Ok(bytes) => bytes,
                    Err(trouble) => return video.set(attempt, Stage::Not(why(trouble))),
                };
                let Some(opened) = commands().map(|c| c.opened()) else {
                    return video.set(attempt, Stage::Not("Postrinch is closing".into()));
                };
                let (issuer, id) = (posted.media.issuer, posted.media.id);
                off_window(
                    "video-file",
                    move || {
                        let copy = opened
                            .and_then(|o| o.keep_social(&account, &issuer, &id, &name, &bytes))
                            .map_err(|e| format!("it could not be kept to play: {e}"))?;
                        let library = video_library::checked(&ready)?;
                        crate::video_player::load(&library)?;
                        Ok::<_, String>(copy.to_string_lossy().into_owned())
                    },
                    move |done| {
                        let stage = match done.and_then(|d| d) {
                            Ok(file) => Stage::Playing(file),
                            Err(e) => Stage::Not(e),
                        };
                        video.set(attempt, stage);
                    },
                );
            },
        );
        if !started {
            video.set(attempt, Stage::Not("Postrinch is not connected yet".into()));
        }
    }
}

/// Why a video is not here, as its box says it.
fn why(trouble: Trouble) -> String {
    match trouble {
        Trouble::Gone => "It is no longer available.".into(),
        Trouble::Bad => "It is not the file its message says: it is damaged.".into(),
        Trouble::TooLarge => "It is too large for Postrinch to download.".into(),
        Trouble::Unreachable => "It could not be downloaded: you are offline.".into(),
        Trouble::Failed => "It could not be downloaded.".into(),
    }
}

#[cfg(test)]
#[path = "social_video_tests.rs"]
mod tests;
