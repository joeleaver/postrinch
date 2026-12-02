//! A message's files saved and opened, on the person's click and no other
//! way. A file is saved where the person says, under its plain name
//! (`received_name`), or opened by the system from a read-only copy in
//! Postrinch's cache; a program is only ever saved.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use rinch::prelude::*;
use rinch::untracked;

use crate::actions::commands;
use crate::notice_board::Attempt;
use crate::notice_object::{Object, Thing};
use crate::off_window::off_window;
use crate::social_accounts::on_engine;
use crate::social_media::{Kind, Media};
use crate::social_media_fetch::{Trouble, read};
use crate::state::State;

/// How a file stands.
#[derive(Debug, Clone, PartialEq)]
pub enum FileState {
    /// This many bytes of it are here.
    Downloading(u64),
    Not(Trouble),
}

/// The files' part of the window's state: those that stand somehow, by
/// [`Media::key`].
#[derive(Clone, Copy)]
pub struct FilesUi {
    pub states: Signal<HashMap<String, FileState>>,
}

impl FilesUi {
    pub fn new() -> Self {
        Self {
            states: Signal::new(HashMap::new()),
        }
    }

    fn set(self, key: &str, state: Option<FileState>) {
        self.states.update(|states| match state {
            Some(state) => {
                states.insert(key.to_owned(), state);
            }
            None => {
                states.remove(key);
            }
        });
    }

    fn downloading(self, key: &str) -> bool {
        untracked(|| {
            self.states
                .with(|s| matches!(s.get(key), Some(FileState::Downloading(_))))
        })
    }
}

/// What is done with a file once its bytes are here.
#[derive(Debug, Clone)]
enum To {
    Save(PathBuf),
    Open,
    Copy,
}

impl To {
    /// What it is in a notice.
    fn action(&self) -> &'static str {
        match self {
            To::Save(_) => "save an attachment",
            To::Open => "open an attachment",
            To::Copy => "copy a picture",
        }
    }
}

impl State {
    /// Open `media` in the system's app for it. Programs are saved instead.
    pub fn open_social_file(self, media: &Media) {
        match media.kind {
            Kind::Program | Kind::Picture => self.save_social_file(media),
            Kind::File | Kind::Video => self.get_social_file(media, To::Open),
        }
    }

    /// Save `media` where the person picks.
    pub fn save_social_file(self, media: &Media) {
        let dialog = rinch::dialogs::save_file().set_file_name(&media.name);
        if let Some(path) = dialog.save() {
            self.get_social_file(media, To::Save(path));
        }
    }

    /// Put the picture `media` on the clipboard.
    pub fn copy_social_picture(self, media: &Media) {
        self.get_social_file(media, To::Copy);
    }

    /// Load `media` and do `to` with it.
    fn get_social_file(self, media: &Media, to: To) {
        let files = self.social.files;
        if files.downloading(&media.key) {
            return;
        }
        let attempt = self.error.start(
            to.action(),
            Object::new(media.key.clone()).of(Thing::social_account(&media.account)),
        );
        files.set(&media.key, Some(FileState::Downloading(0)));
        let (media, for_done) = (media.clone(), media.clone());
        let step = media.size.unwrap_or(0) / 100;
        let key = media.key.clone();
        let at = AtomicU64::new(0);
        let told = move |here: u64| {
            if here - at.load(Relaxed).min(here) >= step.max(64 * 1024) {
                at.store(here, Relaxed);
                let key = key.clone();
                files.states.update_send(move |states| {
                    // Not once it ended: this may come after.
                    if let Some(FileState::Downloading(of)) = states.get_mut(&key) {
                        *of = here;
                    }
                });
            }
        };
        let started = on_engine(
            move |social| async move { read(&social, &media, u64::MAX, &told).await },
            move |answer| self.got_social_file(for_done, to, attempt, answer),
        );
        if !started {
            files.states.update(|states| {
                states.retain(|_, s| !matches!(s, FileState::Downloading(_)));
            });
        }
    }

    fn got_social_file(
        self,
        media: Media,
        to: To,
        attempt: Attempt,
        answer: Result<Result<Vec<u8>, Trouble>, String>,
    ) {
        let files = self.social.files;
        let bytes = match answer.unwrap_or(Err(Trouble::Failed)) {
            Ok(bytes) => bytes,
            Err(trouble) => {
                files.set(&media.key, Some(FileState::Not(trouble)));
                return attempt.failed(failed(&media.name, trouble));
            }
        };
        let name = media.name.clone();
        let key = media.key.clone();
        let Some(commands) = commands() else {
            return files.set(&key, None);
        };
        let opened = commands.opened();
        off_window(
            "social-file",
            move || match to {
                To::Save(path) => std::fs::write(&path, &bytes).map_err(|e| {
                    format!(
                        "{name} was not saved: {}.",
                        crate::social_said::said_of_io(&e)
                    )
                }),
                To::Open => {
                    let (issuer, id) = match media.posted() {
                        Some(p) => (p.media.issuer.as_str(), p.media.id.as_str()),
                        None => ("", media.key.as_str()),
                    };
                    opened
                        .and_then(|o| o.keep_social(&media.account, issuer, id, &name, &bytes))
                        .and_then(open::that_detached)
                        .map_err(|e| {
                            format!(
                                "{name} would not open: {}.",
                                crate::social_said::said_of_io(&e)
                            )
                        })
                }
                To::Copy => copy(&bytes).map_err(|e| format!("{name} was not copied: {e}.")),
            },
            move |done| {
                files.set(&key, None);
                attempt.ended(done.and_then(|d| d));
            },
        );
    }
}

fn copy(bytes: &[u8]) -> Result<(), String> {
    let picture = crate::social_media_decode::decode(bytes)
        .ok_or("it is not a picture Postrinch can show")?
        .into_rgba8();
    let (width, height) = picture.dimensions();
    rinch::clipboard::copy_image(rinch::clipboard::ImageData {
        width: width as usize,
        height: height as usize,
        bytes: picture.into_raw().into(),
    })
    .map_err(|e| {
        tracing::warn!(error = %e, "a picture was not put on the clipboard");
        "the clipboard would not take it".to_owned()
    })
}

/// Why `name` is not here, for a notice.
fn failed(name: &str, trouble: Trouble) -> String {
    match trouble {
        Trouble::Gone => format!("{name} is no longer available."),
        Trouble::Bad => format!("{name} is not the file its message says: it is damaged."),
        Trouble::TooLarge => format!("{name} is too large for Postrinch to download."),
        Trouble::Unreachable => format!("{name} could not be downloaded: you are offline."),
        Trouble::Failed => {
            format!("{name} could not be downloaded.")
        }
    }
}
