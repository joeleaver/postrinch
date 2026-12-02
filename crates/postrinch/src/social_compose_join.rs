//! Files joining a composer's tray (docs/ofscp.md "Writing"): picked with
//! ＋, dropped on the pane, or pasted (a picture, encoded to PNG). Each is
//! read, kept and checked against the home provider's limit off the
//! window's thread, and joins the message it was meant for, whatever is
//! being written by then; Send waits for those still coming.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use postrinch_commands::Commands;
use postrinch_model::mime_for;
use postrinch_store::DraftMedia;
use rinch::file::{FilePicker, LocalFile};

use crate::off_window::off_window;
use crate::social_compose::{Composer, THUMB_MAX, TrayItem, TrayKind};
use crate::social_paste;
use crate::social_profile::data_url;

/// Said of a file before the window has its services.
const NOT_READY: &str = "Postrinch isn't ready to attach files yet.";

impl Composer {
    /// ＋: pick files to attach to what is being written now.
    pub fn pick(self) {
        let message = self.message.get();
        FilePicker::new()
            .multiple(true)
            .set_title("Attach files")
            .open(move |picked| self.attach_to(message, picked));
    }

    /// Attach files dropped on what is being written.
    pub fn attach(self, files: Vec<LocalFile>) {
        self.attach_to(self.message.get(), files);
    }

    /// Attach files to the message numbered `message`: by path where they
    /// have one, else by their bytes, kept here until sent.
    fn attach_to(self, message: u64, files: Vec<LocalFile>) {
        if files.is_empty() {
            return;
        }
        // Once for them all: one refused still says so beside the rest.
        self.change(message, |h| h.error = None);
        let mut on_disk = Vec::new();
        for file in files {
            if !self.expect(message) {
                return;
            }
            let name = file.name().to_owned();
            match file.path() {
                Some(path) => on_disk.push((path.to_path_buf(), name)),
                None => file.read(move |bytes| match bytes {
                    Ok(bytes) => self.gather(message, 1, move |commands, account| {
                        vec![kept_item(commands, account, &name, &bytes)]
                    }),
                    Err(e) => self.arrived(
                        message,
                        Err(format!(
                            "{name} could not be read: {}.",
                            crate::social_said::said_of_io(&e)
                        )),
                    ),
                }),
            }
        }
        if !on_disk.is_empty() {
            self.gather(message, on_disk.len(), move |commands, account| {
                on_disk
                    .into_iter()
                    .map(|(path, name)| disk_item(commands, account, path, name))
                    .collect()
            });
        }
    }

    /// Ctrl+V: a picture on the clipboard, with no text beside it, joins
    /// what is being written. The clipboard is asked off the window's
    /// thread, and the key goes on to paste its text.
    pub fn paste_picture(self) {
        let message = self.message.get();
        if !self.expect(message) {
            return;
        }
        self.pasting.update(|n| *n += 1);
        // After the key is done with, so that the text box asks first and
        // its text, if any, is in before Send stops waiting.
        rinch::run_on_main_thread(move || {
            social_paste::picture(move |picture| {
                let answer = self.when_here(move |picture: Result<Option<Vec<u8>>, String>| {
                    self.pasting.update(|n| *n = n.saturating_sub(1));
                    match picture {
                        Ok(Some(png)) => {
                            self.change(message, |h| h.error = None);
                            self.gather(message, 1, move |commands, account| {
                                vec![kept_item(commands, account, "Pasted picture.png", &png)]
                            });
                        }
                        Ok(None) => self.came_to_nothing(message),
                        Err(e) => self.arrived(
                            message,
                            Err(crate::social_said::logged(
                                &e,
                                "The picture could not be pasted from the clipboard.",
                            )),
                        ),
                    }
                });
                rinch::run_on_main_thread(move || answer(picture));
            });
        });
    }

    /// A file is coming for the message numbered `message`, which goes
    /// where the composer posts now. Returns whether the message is still
    /// being written.
    pub(crate) fn expect(self, message: u64) -> bool {
        let found = self.change(message, |h| {
            h.joining += 1;
            h.send = false;
        });
        self.pin(message);
        found
    }

    /// Make `n` files expected for the message numbered `message` ready on
    /// a thread of their own, for its account.
    fn gather(
        self,
        message: u64,
        n: usize,
        make: impl FnOnce(&Commands, Option<&str>) -> Vec<Result<TrayItem, String>> + Send + 'static,
    ) {
        // Gone meanwhile: nothing is read or kept for it.
        let Some(held) = self.held_of(message) else {
            return;
        };
        let account = held.account().map(str::to_owned);
        let Some(commands) = crate::actions::commands().map(|c| (*c).clone()) else {
            for _ in 0..n {
                self.arrived(message, Err(NOT_READY.into()));
            }
            return;
        };
        off_window(
            "social-attach",
            move || make(&commands, account.as_deref()),
            self.when_here(move |items: Result<Vec<_>, String>| match items {
                Ok(items) => items.into_iter().for_each(|i| self.arrived(message, i)),
                Err(e) => {
                    for _ in 0..n {
                        tracing::warn!(error = %e, "attaching files stopped");
                        let why = format!(
                            "A file could not be attached. {}",
                            crate::social_said::STOPPED
                        );
                        self.arrived(message, Err(why));
                    }
                }
            }),
        );
    }

    /// A file expected for the message numbered `message` is ready, or why
    /// it can't join. With the message gone it is dropped: kept bytes
    /// nothing names are swept by the store.
    pub(crate) fn arrived(self, message: u64, item: Result<TrayItem, String>) {
        let item = item.map(|item| self.numbered(item));
        let media = item.as_ref().ok().map(|i| i.media.clone());
        let found = self.change(message, |h| {
            h.joining = h.joining.saturating_sub(1);
            match item {
                Ok(item) => h.tray.push(item),
                // Send doesn't go without it.
                Err(error) => {
                    h.error = Some(error);
                    h.send = false;
                }
            }
        });
        if !found {
            return;
        }
        if let Some(media) = media {
            self.joined(message, &media);
        }
        self.settle(message);
    }

    /// What was expected for the message numbered `message` was no file
    /// after all.
    pub(crate) fn came_to_nothing(self, message: u64) {
        self.change(message, |h| h.joining = h.joining.saturating_sub(1));
        self.settle(message);
    }

    /// With no more files coming for the message numbered `message`, it is
    /// let go if nothing is in it, whether Send was pressed or not, and
    /// else sent if it was.
    fn settle(self, message: u64) {
        let Some(held) = self.held_of(message) else {
            return;
        };
        if held.joining > 0 {
            return;
        }
        if held.is_empty() {
            self.change(message, |h| h.send = false);
            self.keep_draft(message);
            self.unpin(message);
        } else if held.send {
            self.due.update(|due| due.push(message));
        }
    }
}

/// A file on disk as the tray takes it, a picture drawn.
pub(crate) fn disk_item(
    commands: &Commands,
    account: Option<&str>,
    path: PathBuf,
    name: String,
) -> Result<TrayItem, String> {
    let mime = mime_for(&name).to_owned();
    let kind = TrayKind::of_mime(&mime);
    let media = DraftMedia::File {
        path: path.clone(),
        mime: Some(mime.clone()),
    };
    fits(commands, account, &media)?;
    let (size, thumb) = look(&path, &mime);
    Ok(TrayItem {
        n: 0,
        media,
        name,
        size,
        kind,
        thumb,
        hold: None,
    })
}

/// Bytes with no file behind them (pasted, or dropped from somewhere with
/// no path), kept until they are sent, as the tray takes them.
pub(crate) fn kept_item(
    commands: &Commands,
    account: Option<&str>,
    name: &str,
    bytes: &[u8],
) -> Result<TrayItem, String> {
    let mime = mime_for(name);
    let kept = commands
        .keep_social_bytes(name, Some(mime), bytes)
        .map_err(|e| {
            format!(
                "{name} could not be kept. {}",
                crate::social_said::said_command(&e)
            )
        })?;
    fits(commands, account, &kept.media)?;
    Ok(TrayItem {
        n: 0,
        media: kept.media,
        hold: Some(kept.hold),
        name: name.to_owned(),
        size: Some(bytes.len() as u64),
        kind: TrayKind::of_mime(mime),
        thumb: drawn(mime, bytes),
    })
}

/// A file's size, and a picture's bytes to draw it. One that can't be read
/// is not drawn: its upload says why.
pub(crate) fn look(path: &Path, mime: &str) -> (Option<u64>, Option<Arc<str>>) {
    // A regular file only: reading a device or a FIFO may never end.
    let Some(size) = std::fs::metadata(path)
        .ok()
        .filter(|m| m.is_file())
        .map(|m| m.len())
    else {
        return (None, None);
    };
    let thumb = (TrayKind::of_mime(mime) == TrayKind::Picture && size <= THUMB_MAX)
        .then(|| std::fs::read(path).ok())
        .flatten()
        .and_then(|bytes| drawn(mime, &bytes));
    (Some(size), thumb)
}

/// A picture's bytes as a `data:` URL, unless it is too large to draw.
pub(crate) fn drawn(mime: &str, bytes: &[u8]) -> Option<Arc<str>> {
    (TrayKind::of_mime(mime) == TrayKind::Picture && bytes.len() as u64 <= THUMB_MAX)
        .then(|| data_url(mime, bytes).into())
}

/// An error unless the account's home provider takes `media` (its
/// `maxUploadBytes`). With no account known yet it is checked at Send.
fn fits(commands: &Commands, account: Option<&str>, media: &DraftMedia) -> Result<(), String> {
    match account {
        Some(account) => commands
            .check_social_upload(account, media)
            .map_err(|e| crate::social_said::said_command(&e)),
        None => Ok(()),
    }
}

#[cfg(test)]
#[path = "social_compose_join_tests.rs"]
mod tests;
