//! A video of a message played in place, on the person's click and no
//! other way (docs/ofscp.md, "Media"; design/mockups/ofscp-media.html).
//!
//! Play downloads the video through the media cache, which checks it
//! against its message's hash, and keeps a read-only copy as Open does;
//! then checks the library and loads it, and only then is the player made,
//! from that copy (`video_player`). One plays at a time: Play on another
//! takes the first one's player away.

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

/// The video playing, or on its way to.
#[derive(Debug, Clone, PartialEq)]
pub struct Playing {
    /// Its [`Media::key`].
    pub key: String,
    pub stage: Stage,
}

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
}

impl VideoUi {
    pub fn new() -> Self {
        Self {
            library: Signal::new(Library::Preparing),
            playing: Signal::new(None),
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

    /// How the video `key` stands, if it is the one playing.
    pub fn stage(self, key: &str) -> Option<Stage> {
        self.playing
            .with(|p| p.as_ref().filter(|p| p.key == key).map(|p| p.stage.clone()))
    }

    /// Put `stage` for `key`, if it is still the one playing.
    fn set(self, key: &str, stage: Stage) {
        self.playing.update(|p| {
            if let Some(p) = p.as_mut().filter(|p| p.key == key) {
                p.stage = stage;
            }
        });
    }

    /// Stop whatever plays: its player goes.
    pub fn stop(self) {
        self.playing.set(None);
    }

    /// A callback for the player of `key` to say why it cannot play: heard
    /// after the moment it is said in, as it takes the player away.
    pub fn failed(self, key: String) -> Rc<dyn Fn(String)> {
        Rc::new(move |why: String| {
            let key = key.clone();
            set_timeout(0, move || self.set(&key, Stage::Not(why)));
        })
    }
}

impl State {
    /// Play `media` in place: download it, and make its player once it is
    /// here and the library is loaded.
    pub fn play_video(self, media: &Media) {
        let video = self.social.video;
        let Some(ready) = untracked(|| video.library.with(|l| l.ready().cloned())) else {
            return;
        };
        let Some(posted) = media.posted().cloned() else {
            return;
        };
        let key = media.key.clone();
        video.playing.set(Some(Playing {
            key: key.clone(),
            stage: Stage::Downloading(0),
        }));
        let step = media.size.unwrap_or(0) / 100;
        let at = AtomicU64::new(0);
        let told_key = key.clone();
        let told = move |here: u64| {
            if here - at.load(Relaxed).min(here) >= step.max(64 * 1024) {
                at.store(here, Relaxed);
                let key = told_key.clone();
                video.playing.update_send(move |p| {
                    if let Some(p) = p.as_mut().filter(|p| p.key == key)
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
                    Err(trouble) => return video.set(&key, Stage::Not(why(trouble))),
                };
                let Some(opened) = commands().map(|c| c.opened()) else {
                    return video.set(&key, Stage::Not("Postrinch is closing".into()));
                };
                let (issuer, id) = (posted.media.issuer, posted.media.id);
                let made = key.clone();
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
                        video.set(&made, stage);
                    },
                );
            },
        );
        if !started {
            video.set(
                &media.key,
                Stage::Not("Postrinch is not connected yet".into()),
            );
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
