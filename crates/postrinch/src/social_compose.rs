//! A composer's state (docs/ofscp.md "Writing", the authoring mockup's
//! composer): its text, the tray of pictures, videos and files above it,
//! the message being edited, and the draft it sends. Files join the tray
//! picked with ＋, dropped on the pane, or pasted (a picture, encoded to
//! PNG); each is checked against the home provider's limit as it joins.

use std::collections::HashMap;

use postrinch_commands::{Commands, SocialItem, size_text};
use postrinch_model::mime_for;
use postrinch_social::DraftFileUpload;
use postrinch_store::{ContentKind, DraftMedia, PlaceRef, SocialDraft, social_account_key};
use rinch::file::{FilePicker, LocalFile};
use rinch::prelude::*;
use serde_json::Value;

use crate::social_compose_held::Held;
use crate::social_compose_upload::{DraftAt, WriteTo};
use crate::social_stream::MessageAt;
use crate::social_stream_shown::written_text;

/// Pictures larger than this show in the tray by name, not drawn.
pub(crate) const THUMB_MAX: u64 = 8 * 1024 * 1024;

/// What a tray tile shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayKind {
    Picture,
    Video,
    File,
}

impl TrayKind {
    pub fn of_mime(mime: &str) -> Self {
        if mime.starts_with("image/") {
            Self::Picture
        } else if mime.starts_with("video/") {
            Self::Video
        } else {
            Self::File
        }
    }
}

/// One picture, video or file in the tray, with ✕.
#[derive(Debug, Clone, PartialEq)]
pub struct TrayItem {
    /// Its place in this composer's tray, for ✕.
    pub n: u64,
    pub media: DraftMedia,
    pub name: String,
    pub size: Option<u64>,
    pub kind: TrayKind,
    /// A picture's bytes as a `data:` URL, to draw it.
    pub thumb: Option<String>,
}

impl TrayItem {
    /// The tile's label: "rack-tour.mp4 · 48 MB".
    pub fn label(&self) -> String {
        match self.size {
            Some(size) => format!("{} · {}", self.name, size_text(size)),
            None => self.name.clone(),
        }
    }
}

/// The message a composer is editing.
#[derive(Debug, Clone, PartialEq)]
pub struct Editing {
    pub at: MessageAt,
}

/// A composer's signals. `Copy`, like the window's state; each composer
/// (the stream's, the thread's) has its own.
#[derive(Clone, Copy)]
pub struct Composer {
    /// Where it posts.
    pub to: Signal<Option<WriteTo>>,
    pub text: Signal<String>,
    pub tray: Signal<Vec<TrayItem>>,
    /// The draft it is kept as, once a file joins or Send is first pressed:
    /// its id is the post's client id, so Send pressed again after a
    /// failure queues it once. None again after each send.
    pub draft: Signal<Option<DraftAt>>,
    pub editing: Signal<Option<Editing>>,
    pub error: Signal<Option<String>>,
    /// Files are being dragged over its pane.
    pub dragging: Signal<bool>,
    /// What it writes for: a view's tab, or a thread
    /// (social_compose_held.rs), and what is kept for the others.
    pub(crate) key: Signal<String>,
    pub(crate) elsewhere: Signal<HashMap<String, Held>>,
    /// What was being written before ✎.
    pub(crate) before: Signal<Option<Box<Held>>>,
    /// The drafts' files going up, up and failed, of every composer.
    pub(crate) uploads: Signal<Vec<DraftFileUpload>>,
    /// Counts changes of the text, to save the draft after the last.
    pub(crate) keys: Signal<u64>,
    /// The places whose draft has been looked for, by what was written for.
    pub(crate) resumed: Signal<Vec<(String, WriteTo)>>,
    /// The next tray item's `n`.
    next: Signal<u64>,
}

impl Composer {
    /// A composer that hears of its uploads through `uploads`.
    pub fn new(uploads: Signal<Vec<DraftFileUpload>>) -> Self {
        Self {
            to: Signal::new(None),
            text: Signal::new(String::new()),
            tray: Signal::new(Vec::new()),
            draft: Signal::new(None),
            editing: Signal::new(None),
            error: Signal::new(None),
            dragging: Signal::new(false),
            key: Signal::new(String::new()),
            elsewhere: Signal::new(HashMap::new()),
            before: Signal::new(None),
            uploads,
            keys: Signal::new(0),
            resumed: Signal::new(Vec::new()),
            next: Signal::new(0),
        }
    }

    /// Whether Send has something to send.
    pub fn ready(self) -> bool {
        sendable(&self.text.get(), self.tray.with(Vec::len))
    }

    /// Done with this message: what was being written before editing comes
    /// back, else it is empty for the next.
    pub fn clear(self) {
        let before = self.before.get().map(|b| *b).unwrap_or_default();
        batch(|| {
            self.error.set(None);
            self.put(before);
        });
    }

    /// Write `item` again: its text, and its files in the tray.
    pub fn edit(self, item: &SocialItem) {
        let m = &item.message;
        let kept: Vec<Value> = m
            .message
            .get("attachments")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let tray = kept
            .into_iter()
            .map(|attachment| self.numbered(uploaded_item(attachment)))
            .collect();
        self.begin_edit(MessageAt::of(item), written_text(m), tray);
    }

    /// Edit the message at `at`, keeping what was being written.
    pub fn begin_edit(self, at: MessageAt, text: String, tray: Vec<TrayItem>) {
        let before = match self.before.get() {
            // ✎ on another message while editing one.
            Some(before) if self.editing.get().is_some() => before,
            _ => Box::new(self.held()),
        };
        batch(|| {
            self.error.set(None);
            self.put(Held {
                text,
                tray,
                draft: None,
                editing: Some(Editing { at }),
                before: Some(before),
            });
        });
    }

    /// The tray's media, in order.
    pub fn attachments(self) -> Vec<DraftMedia> {
        self.tray
            .with(|t| t.iter().map(|i| i.media.clone()).collect())
    }

    /// The draft Send queues, under the id `id`.
    pub fn draft_to_send(
        self,
        id: &str,
        place: &PlaceRef,
        reply_to: Option<&str>,
        kind: ContentKind,
    ) -> SocialDraft {
        draft_of(
            id,
            place,
            reply_to,
            kind,
            &self.text.get(),
            self.attachments(),
        )
    }

    /// ✕ on a tile.
    pub fn remove(self, n: u64) {
        let Some(item) = self.tray.with(|t| t.iter().find(|i| i.n == n).cloned()) else {
            return;
        };
        self.tray.update(|t| t.retain(|i| i.n != n));
        self.taken_out(&self.key.get(), &item.media);
    }

    /// ＋: pick files to attach.
    pub fn pick(self) {
        FilePicker::new()
            .multiple(true)
            .set_title("Attach files")
            .open(move |picked| self.attach(picked));
    }

    /// Attach files picked or dropped: by path where they have one, else
    /// by their bytes, kept here until sent.
    pub fn attach(self, files: Vec<LocalFile>) {
        // Once for them all: one refused still says so beside the rest.
        let (key, to) = (self.key.get(), self.to.get());
        self.error.set(None);
        for file in files {
            let name = file.name().to_owned();
            let mime = mime_for(&name).to_owned();
            let kind = TrayKind::of_mime(&mime);
            let size = file.size();
            match file.path().map(std::path::Path::to_path_buf) {
                Some(path) => {
                    let media = DraftMedia::File {
                        path,
                        mime: Some(mime.clone()),
                    };
                    let item = TrayItem {
                        n: 0,
                        media,
                        name,
                        size: Some(size),
                        kind,
                        thumb: None,
                    };
                    // It joins at once, so Send takes it; a picture is
                    // drawn once its bytes are read.
                    let Some(n) = self.join(&key, to.clone(), item) else {
                        continue;
                    };
                    if kind == TrayKind::Picture && size <= THUMB_MAX {
                        let key = key.clone();
                        file.read(move |bytes| {
                            let Ok(bytes) = bytes else { return };
                            self.with_tray(&key, |tray| {
                                if let Some(item) = tray.iter_mut().find(|i| i.n == n) {
                                    item.thumb = Some(data_url(&mime, &bytes));
                                }
                            });
                        });
                    }
                }
                None => {
                    let (key, to) = (key.clone(), to.clone());
                    file.read(move |bytes| match bytes {
                        Ok(bytes) => self.keep(&key, to, &name, &mime, &bytes),
                        Err(e) => self
                            .error
                            .set(Some(format!("{name} could not be read: {e}"))),
                    })
                }
            }
        }
    }

    /// Ctrl+V with a picture on the clipboard: encode it to PNG and keep
    /// it. Returns whether there was one, so the key goes on to paste
    /// text otherwise.
    pub fn paste_picture(self) -> bool {
        if !rinch::clipboard::has_image() {
            return false;
        }
        let (key, to) = (self.key.get(), self.to.get());
        self.error.set(None);
        rinch::clipboard::paste_image_async(move |image| {
            let png = image
                .map_err(|e| e.to_string())
                .and_then(|i| crate::social_paste::encode_png(i.width, i.height, &i.bytes));
            // The clipboard answers on a thread of its own; the picture is
            // kept back on the window's.
            rinch::run_on_main_thread(move || match png {
                Ok(png) => self.keep(&key, to, "Pasted picture.png", "image/png", &png),
                Err(e) => self
                    .error
                    .set(Some(format!("The picture could not be pasted: {e}"))),
            });
        });
        true
    }

    /// Keep bytes with no file behind them (pasted, or dropped from
    /// somewhere with no path) until they are sent.
    fn keep(self, key: &str, to: Option<WriteTo>, name: &str, mime: &str, bytes: &[u8]) {
        let Some(commands) = crate::actions::commands() else {
            return;
        };
        match commands.keep_social_bytes(name, Some(mime), bytes) {
            Ok(media) => {
                let kind = TrayKind::of_mime(mime);
                let thumb = (kind == TrayKind::Picture && bytes.len() as u64 <= THUMB_MAX)
                    .then(|| data_url(mime, bytes));
                self.join(
                    key,
                    to,
                    TrayItem {
                        n: 0,
                        media,
                        name: name.to_owned(),
                        size: Some(bytes.len() as u64),
                        kind,
                        thumb,
                    },
                );
            }
            Err(e) => self
                .error
                .set(Some(format!("{name} could not be kept: {e}"))),
        }
    }

    /// Put `item` in the tray of what is written for `key`, if its
    /// account's provider takes it: its number there.
    fn join(self, key: &str, to: Option<WriteTo>, item: TrayItem) -> Option<u64> {
        let account = match self.editing.get() {
            Some(editing) => editing.at.account,
            None => to
                .as_ref()
                .map(|to| to.place.account.clone())
                .unwrap_or_default(),
        };
        if let Some(commands) = crate::actions::commands()
            && let Err(e) = fits(&commands, &account, &item.media)
        {
            self.error.set(Some(e));
            return None;
        }
        let item = self.numbered(item);
        let (n, media) = (item.n, item.media.clone());
        self.with_tray(key, |t| t.push(item));
        self.joined(key, to, &media);
        Some(n)
    }

    pub(crate) fn numbered(self, item: TrayItem) -> TrayItem {
        let n = self.next.get();
        self.next.set(n + 1);
        TrayItem { n, ..item }
    }
}

/// An error, said in the composer, unless the account's home provider
/// takes `media` (its `maxUploadBytes`). An account not chosen yet is
/// checked at Send.
fn fits(commands: &Commands, account: &str, media: &DraftMedia) -> Result<(), String> {
    if account.is_empty() {
        return Ok(());
    }
    commands
        .check_social_upload(account, media)
        .map_err(|e| e.to_string())
}

/// Whether there is something to send: words, or a file.
pub fn sendable(text: &str, files: usize) -> bool {
    !text.trim().is_empty() || files > 0
}

/// The draft a composer sends: its text trimmed, its files in order.
pub fn draft_of(
    id: &str,
    place: &PlaceRef,
    reply_to: Option<&str>,
    kind: ContentKind,
    text: &str,
    attachments: Vec<DraftMedia>,
) -> SocialDraft {
    SocialDraft {
        id: id.to_owned(),
        account: social_account_key(&place.account),
        place: Some(place.id.clone()),
        reply_to: reply_to.map(str::to_owned),
        updated: 0,
        kind,
        title: None,
        body: text.trim().to_owned(),
        tags: Vec::new(),
        cover: None,
        attachments,
    }
}

/// A file the message carries already, as the tray shows it while the
/// message is edited.
pub fn uploaded_item(attachment: Value) -> TrayItem {
    let str_of = |k: &str| attachment.get(k).and_then(Value::as_str).map(str::to_owned);
    let mime = str_of("mime").unwrap_or_default();
    let name = str_of("filename").unwrap_or_else(|| "Attachment".into());
    let size = attachment.get("size").and_then(Value::as_u64);
    TrayItem {
        n: 0,
        kind: TrayKind::of_mime(&mime),
        name,
        size,
        thumb: None,
        media: DraftMedia::Uploaded { attachment },
    }
}

pub(crate) fn data_url(mime: &str, bytes: &[u8]) -> String {
    use base64::Engine as _;
    let data = base64::engine::general_purpose::STANDARD.encode(bytes);
    format!("data:{mime};base64,{data}")
}

#[cfg(test)]
#[path = "social_compose_tests.rs"]
mod tests;
