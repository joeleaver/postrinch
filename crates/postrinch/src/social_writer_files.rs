//! Files joining the article and memo editor (docs/ofscp.md "Writing"): an
//! article's cover, pictures placed at the caret, and videos and other
//! files after the text, which rinch's editor cannot place (rinch#3091); a
//! memo's pictures under its text. Each is picked, dropped or pasted, read
//! and checked off the window's thread as the composer's tray files are
//! (social_compose_join.rs), and uploads once the draft keeps it.

use std::io;

use postrinch_commands::Commands;
use postrinch_store::{ContentKind, DraftMedia};
use rinch::file::{FilePicker, LocalFile};

use crate::off_window::off_window;
use crate::social_compose::{TrayItem, TrayKind};
use crate::social_compose_draft::{Seen, seen};
use crate::social_compose_join::{disk_item, kept_item};
use crate::social_said::{STOPPED, logged, said_of_io};
use crate::social_upload_heard::{TileUpload, tile_upload, uploading};
use crate::social_writer::{Writer, tile_number};

/// The kinds of picture a picker offers for a cover or the body.
const PICTURES: [&str; 5] = ["png", "jpg", "jpeg", "gif", "webp"];

/// Keeping `bytes`, named `name`, as a file to send.
fn kept(
    name: String,
    bytes: Vec<u8>,
) -> impl FnOnce(&Commands, Option<&str>) -> Vec<Result<TrayItem, String>> + Send + 'static {
    move |commands, account| vec![kept_item(commands, account, &name, &bytes)]
}

/// Said of a file before the window has its services.
const NOT_READY: &str = "Postrinch isn't ready to attach files yet.";

/// Where files joining the editor go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Goes {
    /// An article's cover.
    Cover,
    /// Into an article's body where the caret was when they were asked
    /// for, which the editor keeps under this number.
    Caret(u64),
    /// After an article's text, or under a memo's.
    After,
}

impl Writer {
    /// Pick files to go where `goes` says: one picture for the cover,
    /// pictures for the body, anything else after the text.
    pub fn pick(self, goes: Goes) {
        let picker = match goes {
            Goes::Cover => FilePicker::new()
                .set_title("Choose a cover")
                .add_filter("Pictures", &PICTURES),
            Goes::Caret(_) => FilePicker::new()
                .multiple(true)
                .set_title("Add pictures")
                .add_filter("Pictures", &PICTURES),
            Goes::After => FilePicker::new().multiple(true).set_title("Attach files"),
        };
        picker.open(move |picked| self.attach(picked, goes));
    }

    /// Files dropped or picked go where `goes` says: by path where they
    /// have one, else by their bytes, kept here until sent. Each counts in
    /// `joining` from now until it is in the draft, or has failed: a
    /// Publish pressed meanwhile waits for it.
    pub fn attach(self, files: Vec<LocalFile>, goes: Goes) {
        if files.is_empty() {
            return;
        }
        self.error.set(None);
        let mut on_disk = Vec::new();
        for file in files {
            let name = file.name().to_owned();
            match file.path() {
                Some(path) => on_disk.push((path.to_path_buf(), name)),
                None => {
                    self.joining.update(|n| *n += 1);
                    let session = self.session.get();
                    file.read(move |bytes| self.read(session, name, bytes, goes));
                }
            }
        }
        if !on_disk.is_empty() {
            self.joining.update(|j| *j += on_disk.len());
            let session = self.session.get();
            let n = on_disk.len();
            self.make_ready(session, goes, n, move |commands, account| {
                on_disk
                    .into_iter()
                    .map(|(path, name)| disk_item(commands, account, path, name))
                    .collect()
            });
        }
    }

    /// The bytes of a file with no path, `name`, asked for in the opening
    /// `session`, were read: they are kept, still counted as joining.
    pub(crate) fn read(self, session: u64, name: String, bytes: io::Result<Vec<u8>>, goes: Goes) {
        match bytes {
            Ok(bytes) => self.make_ready(session, goes, 1, kept(name, bytes)),
            Err(e) => self.arrived(
                session,
                goes,
                Err(format!("{name} could not be read: {}.", said_of_io(&e))),
            ),
        }
    }

    /// Bytes with no file behind them, pasted or dropped, named `name`.
    pub fn take_bytes(self, name: String, bytes: Vec<u8>, goes: Goes) {
        self.joining.update(|n| *n += 1);
        self.make_ready(self.session.get(), goes, 1, kept(name, bytes));
    }

    /// Ctrl+V in a memo's text: a picture on the clipboard, with no text
    /// beside it, goes under the text. The key goes on to paste its text.
    pub fn paste_picture(self) {
        let session = self.pasting();
        rinch::run_on_main_thread(move || {
            crate::social_paste::picture(move |picture| {
                rinch::run_on_main_thread(move || self.pasted(session, picture));
            });
        });
    }

    /// A paste starts: it counts as joining while the clipboard is read,
    /// so that a Publish waits for it. Returns the opening it is for.
    pub(crate) fn pasting(self) -> u64 {
        self.joining.update(|n| *n += 1);
        self.session.get()
    }

    /// The clipboard was read for a paste in the opening `session`: its
    /// picture is kept, still counted as joining; with none, nothing joins.
    pub(crate) fn pasted(self, session: u64, picture: Result<Option<Vec<u8>>, String>) {
        match picture {
            Ok(Some(png)) => {
                let name = "Pasted picture.png".to_owned();
                self.make_ready(session, Goes::After, 1, kept(name, png));
            }
            Ok(None) => {
                if self.still(session) {
                    self.joining.update(|n| *n = n.saturating_sub(1));
                }
            }
            Err(e) => self.arrived(
                session,
                Goes::After,
                Err(logged(
                    &e,
                    "The picture could not be pasted from the clipboard.",
                )),
            ),
        }
    }

    /// Make `n` files, already counted as joining, ready on a thread of
    /// their own, for the account it is written from.
    fn make_ready(
        self,
        session: u64,
        goes: Goes,
        n: usize,
        make: impl FnOnce(&Commands, Option<&str>) -> Vec<Result<TrayItem, String>> + Send + 'static,
    ) {
        if !self.still(session) {
            return;
        }
        let Some(commands) = crate::actions::commands().map(|c| (*c).clone()) else {
            for _ in 0..n {
                self.arrived(session, goes, Err(NOT_READY.into()));
            }
            return;
        };
        let account = self.account.get();
        off_window(
            "social-writer-attach",
            move || make(&commands, Some(&account)),
            move |items| self.made(session, goes, n, items),
        );
    }

    /// The `n` files made ready for the opening `session` arrive, or why
    /// they could not be.
    pub(crate) fn made(
        self,
        session: u64,
        goes: Goes,
        n: usize,
        items: Result<Vec<Result<TrayItem, String>>, String>,
    ) {
        match items {
            Ok(items) => items
                .into_iter()
                .for_each(|i| self.arrived(session, goes, i)),
            Err(e) => {
                tracing::warn!(error = %e, "attaching files stopped");
                for _ in 0..n {
                    let why = format!("A file could not be attached. {STOPPED}");
                    self.arrived(session, goes, Err(why));
                }
            }
        }
    }

    /// A file asked for in the opening `session` is ready to go where
    /// `goes` says, or why it can't. It stops counting as joining once it
    /// is in the draft (or has said why not), so that a Publish waiting
    /// for it sends it. One for an opening gone is dropped: kept bytes
    /// nothing names are swept by the store.
    fn arrived(self, session: u64, goes: Goes, item: Result<TrayItem, String>) {
        if !self.still(session) {
            return;
        }
        self.place(goes, item);
        self.joining.update(|n| *n = n.saturating_sub(1));
    }

    /// Put `item` where `goes` says, and keep it; or say why it can't be.
    fn place(self, goes: Goes, item: Result<TrayItem, String>) {
        let item = match item {
            Ok(item) => TrayItem {
                n: tile_number(),
                ..item
            },
            Err(error) => {
                // Publish doesn't go without it.
                self.publish.set(false);
                self.error.set(Some(error));
                return;
            }
        };
        let picture = item.kind == TrayKind::Picture;
        let article = self.kind.get() == ContentKind::Article;
        match goes {
            Goes::Cover if !picture => {
                // As with any file that can't go: Publish doesn't go
                // without it, and the person sees why.
                self.publish.set(false);
                self.error.set(Some(format!(
                    "{} is not a picture, so it can\u{2019}t be the cover.",
                    item.name
                )));
                return;
            }
            Goes::Cover => self.cover.set(Some(item)),
            Goes::Caret(asked) if picture && article => {
                let (n, name, media) = (item.n, item.name.clone(), item.media.clone());
                self.pictures.update(|p| p.push(item));
                self.draw(vec![(n, media)]);
                // The body places it at once (the editor's effect), and its
                // change keeps it.
                self.placing.update(|p| p.push((asked, n, name)));
                return;
            }
            Goes::Caret(_) | Goes::After => self.files.update(|f| f.push(item)),
        }
        self.dirty.set(true);
        self.save();
    }

    /// ✕ on a file after the text or under a memo.
    pub fn remove_file(self, n: u64) {
        self.files.update(|f| f.retain(|i| i.n != n));
        self.dirty.set(true);
        self.save();
    }

    /// ✕ on the cover.
    pub fn remove_cover(self) {
        self.cover.set(None);
        self.dirty.set(true);
        self.save();
    }

    /// A picture read for the caret could not be placed there (the caret
    /// was in code): it shows after the text instead.
    pub fn not_placed(self, n: u64) {
        let Some(item) = self.pictures.with(|p| p.iter().find(|i| i.n == n).cloned()) else {
            return;
        };
        self.pictures.update(|p| p.retain(|i| i.n != n));
        self.files.update(|f| f.push(item));
        self.dirty.set(true);
        self.save();
    }

    /// How a tile's file stands.
    pub fn tile_upload(self, media: &DraftMedia) -> TileUpload {
        match self.draft.get() {
            Some(draft) => self.uploads.with(|heard| tile_upload(heard, &draft, media)),
            None => TileUpload::Quiet,
        }
    }

    /// Which of its files is going up, of how many.
    pub fn uploading(self) -> Option<(usize, usize)> {
        let draft = self.draft.get()?;
        let kept = self.kept.get();
        let items: Vec<TrayItem> = self
            .cover
            .get()
            .into_iter()
            .chain(self.pictures.get())
            .chain(self.files.get())
            .filter(|i| kept.contains(&i.media))
            .collect();
        self.uploads.with(|heard| uploading(heard, &draft, &items))
    }

    /// Show the sizes and pictures of the files of a draft opened, looked
    /// at off the window's thread.
    pub(crate) fn look_at_files(self) {
        // Only what to look at goes to the thread, not the tiles' holds.
        let items: Vec<(u64, DraftMedia)> = self
            .cover
            .get()
            .into_iter()
            .chain(self.files.get())
            .map(|i| (i.n, i.media))
            .collect();
        // A post's own, being edited, are drawn from its provider.
        self.fetch_posted(items.clone(), false);
        let Some(commands) = crate::actions::commands().map(|c| (*c).clone()) else {
            return;
        };
        if items.is_empty() {
            return;
        }
        let session = self.session.get();
        off_window(
            "social-writer-files",
            move || -> Vec<(u64, Seen)> {
                items
                    .into_iter()
                    .map(|(n, media)| (n, seen(&commands, &media)))
                    .collect()
            },
            move |looked| match looked {
                Ok(looked) if self.still(session) => self.looked(looked),
                Ok(_) => {}
                Err(error) => tracing::warn!(error, "a draft's files could not be looked at"),
            },
        );
    }

    /// The files of a draft opened were looked at: their sizes, and the
    /// pictures among them drawn.
    pub(crate) fn looked(self, looked: Vec<(u64, Seen)>) {
        let fill = |item: &mut TrayItem| {
            if let Some((_, (size, thumb))) = looked.iter().find(|(n, _)| *n == item.n) {
                item.size = size.or(item.size);
                item.thumb = thumb.clone().or(item.thumb.take());
            }
        };
        self.cover.update(|c| c.iter_mut().for_each(fill));
        self.files.update(|f| f.iter_mut().for_each(fill));
    }
}

/// What the editor's foot says of its files: that some are still being
/// read, else which is going up, of how many.
pub fn files_status(joining: usize, uploading: Option<(usize, usize)>) -> String {
    match (joining, uploading) {
        (0, Some((at, of))) => format!("Uploading {at} of {of}\u{2026}"),
        (0, None) => String::new(),
        _ => "Attaching\u{2026}".to_owned(),
    }
}

#[cfg(test)]
#[path = "social_writer_files_tests.rs"]
mod tests;
