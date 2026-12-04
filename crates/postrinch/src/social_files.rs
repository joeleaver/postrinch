//! A message's files saved and opened, on the person's click and no other
//! way. A file is saved where the person says, under its plain name
//! (`received_name`), or opened by the system from a read-only copy in
//! Postrinch's cache; a program is only ever saved.
//!
//! A file is read once at a time: what is asked of it while it comes (Save…
//! while Copy reads it) waits for those bytes and is done with them too.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use postrinch_store::social_account_key;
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
/// [`Media::key`], and what is to be done with those on their way.
#[derive(Clone, Copy)]
pub struct FilesUi {
    pub states: Signal<HashMap<String, FileState>>,
    loads: Signal<Loads>,
}

/// The files on their way, by [`Media::key`].
#[derive(Default)]
struct Loads {
    by_key: HashMap<String, Load>,
    /// The number of the last load set out.
    last: u64,
}

/// A file on its way: which load of it this is, and what waits for it.
struct Load {
    id: u64,
    jobs: Vec<Job>,
}

/// Something to do with a file once its bytes are here, and the notice
/// that tells how it went.
struct Job {
    to: To,
    attempt: Attempt,
}

impl FilesUi {
    pub fn new() -> Self {
        Self {
            states: Signal::new(HashMap::new()),
            loads: Signal::new(Loads::default()),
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

    /// Change what is on its way, which nothing drawn depends on.
    fn change<T>(self, change: impl FnOnce(&mut Loads) -> T) -> T {
        untracked(|| {
            let mut out = None;
            self.loads.update(|l| out = Some(change(l)));
            out.expect("changed")
        })
    }

    /// Whether `to` is already waiting for the file `key`: asked twice, it
    /// is done once.
    fn waits(self, key: &str, to: &To) -> bool {
        untracked(|| {
            self.loads.with(|l| {
                l.by_key
                    .get(key)
                    .is_some_and(|load| load.jobs.iter().any(|job| job.to == *to))
            })
        })
    }

    /// Have `job` wait for the file `key` if it is on its way; else give it
    /// back.
    fn join(self, key: &str, job: Job) -> Option<Job> {
        self.change(|l| match l.by_key.get_mut(key) {
            Some(load) => {
                load.jobs.push(job);
                None
            }
            None => Some(job),
        })
    }

    /// Note that the file `key` sets out with `job` waiting for it: the
    /// load's number.
    fn set_out(self, key: &str, job: Job) -> u64 {
        let id = self.change(|l| {
            l.last += 1;
            let load = Load {
                id: l.last,
                jobs: vec![job],
            };
            l.by_key.insert(key.to_owned(), load);
            l.last
        });
        self.set(key, Some(FileState::Downloading(0)));
        id
    }

    /// What waited for the load `id` of the file `key`, which ended; `None`
    /// when it is no longer the one asked for.
    fn ended(self, key: &str, id: u64) -> Option<Vec<Job>> {
        self.change(|l| match l.by_key.get(key) {
            Some(load) if load.id == id => l.by_key.remove(key).map(|load| load.jobs),
            _ => None,
        })
    }

    /// The file `key` was done with: it stands for nothing now, unless it
    /// was asked for again meanwhile and is on its way once more.
    fn settled(self, key: &str) {
        let again = untracked(|| self.loads.with(|l| l.by_key.contains_key(key)));
        if !again {
            self.set(key, None);
        }
    }

    /// Forget the files of the account `actor`, which is removed: how they
    /// stood, and what waited for those on their way.
    pub fn forget(self, actor: &str) {
        let of = format!("{}|", social_account_key(actor));
        // Their notices go with them: there is no account to say it of.
        let going: Vec<Load> = self.change(|l| {
            let going = l.by_key.extract_if(|key, _| key.starts_with(&of));
            going.map(|(_, load)| load).collect()
        });
        drop(going);
        self.states
            .update(|states| states.retain(|key, _| !key.starts_with(&of)));
    }

    /// Forget everything on its way: there is nothing to load it with.
    fn give_up_all(self) {
        let going = self.change(|l| std::mem::take(&mut l.by_key));
        drop(going);
        self.states.update(|states| {
            states.retain(|_, s| !matches!(s, FileState::Downloading(_)));
        });
    }
}

/// What is done with a file once its bytes are here.
#[derive(Debug, Clone, PartialEq)]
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

    /// Load `media` and do `to` with it; with the bytes on their way
    /// already, if they are.
    fn get_social_file(self, media: &Media, to: To) {
        let files = self.social.files;
        if files.waits(&media.key, &to) {
            return;
        }
        let attempt = self.error.start(
            to.action(),
            Object::new(media.key.clone()).of(Thing::social_account(&media.account)),
        );
        let Some(job) = files.join(&media.key, Job { to, attempt }) else {
            return;
        };
        let id = files.set_out(&media.key, job);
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
            move |answer| self.got_social_file(for_done, id, answer),
        );
        if !started {
            files.give_up_all();
        }
    }

    fn got_social_file(
        self,
        media: Media,
        id: u64,
        answer: Result<Result<Vec<u8>, Trouble>, String>,
    ) {
        let files = self.social.files;
        // Forgotten while it came: its account was removed.
        let Some(jobs) = files.ended(&media.key, id) else {
            return;
        };
        let bytes = match answer.unwrap_or(Err(Trouble::Failed)) {
            Ok(bytes) => bytes,
            Err(trouble) => {
                files.set(&media.key, Some(FileState::Not(trouble)));
                for job in jobs {
                    job.attempt.failed(failed(&media.name, trouble));
                }
                return;
            }
        };
        let key = media.key.clone();
        let Some(commands) = commands() else {
            return files.set(&key, None);
        };
        let opened = commands.opened();
        let (tos, attempts): (Vec<To>, Vec<Attempt>) =
            jobs.into_iter().map(|job| (job.to, job.attempt)).unzip();
        off_window(
            "social-file",
            move || {
                let opened = opened.as_ref().map_err(crate::social_said::said_of_io);
                tos.into_iter()
                    .map(|to| done_with(&media, &bytes, to, opened))
                    .collect::<Vec<_>>()
            },
            move |done| {
                files.settled(&key);
                for (n, attempt) in attempts.into_iter().enumerate() {
                    let this = done.as_ref().map_err(Clone::clone);
                    attempt.ended(this.and_then(|d| d[n].clone()));
                }
            },
        );
    }
}

/// Do `to` with `media`'s `bytes`, giving copies to other programs from
/// `opened` (or saying why there are none).
fn done_with(
    media: &Media,
    bytes: &[u8],
    to: To,
    opened: Result<&postrinch_commands::Opened, &str>,
) -> Result<(), String> {
    let name = &media.name;
    let said = crate::social_said::said_of_io;
    match to {
        To::Save(path) => std::fs::write(&path, bytes)
            .map(|()| crate::mark_of_web::from_internet(&path))
            .map_err(|e| format!("{name} was not saved: {}.", said(&e))),
        To::Open => {
            let (issuer, id) = match media.posted() {
                Some(p) => (p.media.issuer.as_str(), p.media.id.as_str()),
                None => ("", media.key.as_str()),
            };
            let opened = opened.map_err(|why| format!("{name} would not open: {why}."))?;
            opened
                .keep_social(&media.account, issuer, id, name, bytes)
                .and_then(open::that_detached)
                .map_err(|e| format!("{name} would not open: {}.", said(&e)))
        }
        To::Copy => copy(bytes).map_err(|e| format!("{name} was not copied: {e}.")),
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

#[cfg(test)]
#[path = "social_files_tests.rs"]
mod tests;
