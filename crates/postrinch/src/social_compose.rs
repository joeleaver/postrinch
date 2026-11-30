//! A composer's state (docs/ofscp.md "Writing", the authoring mockup's
//! composer): its text, the tray of pictures, videos and files above it,
//! the message being edited, and the draft it sends. Files join the tray
//! picked with ＋, dropped on the pane, or pasted (a picture, encoded to
//! PNG); each is checked against the home provider's limit as it joins.

use postrinch_commands::{Commands, SocialItem, size_text};
use postrinch_model::mime_for;
use postrinch_store::{ContentKind, DraftMedia, PlaceRef, SocialDraft, social_account_key};
use rinch::file::{FilePicker, LocalFile};
use rinch::prelude::*;
use serde_json::Value;

use crate::social_stream::MessageAt;
use crate::social_stream_shown::written_text;

/// Pictures larger than this show in the tray by name, not drawn.
const THUMB_MAX: u64 = 8 * 1024 * 1024;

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
    /// The account it writes from, for checking files as they join.
    pub account: Signal<String>,
    pub text: Signal<String>,
    pub tray: Signal<Vec<TrayItem>>,
    /// The draft's id once Send is first pressed: the post's client id, so
    /// Send pressed again after a failure queues it once. None again after
    /// each send.
    pub draft_id: Signal<Option<String>>,
    pub editing: Signal<Option<Editing>>,
    pub error: Signal<Option<String>>,
    /// Files are being dragged over its pane.
    pub dragging: Signal<bool>,
    /// The next tray item's `n`.
    next: Signal<u64>,
}

impl Composer {
    pub fn new() -> Self {
        Self {
            account: Signal::new(String::new()),
            text: Signal::new(String::new()),
            tray: Signal::new(Vec::new()),
            draft_id: Signal::new(None),
            editing: Signal::new(None),
            error: Signal::new(None),
            dragging: Signal::new(false),
            next: Signal::new(0),
        }
    }

    /// Whether Send has something to send.
    pub fn ready(self) -> bool {
        sendable(&self.text.get(), self.tray.with(Vec::len))
    }

    /// Empty it for the next message.
    pub fn clear(self) {
        self.text.set(String::new());
        self.tray.set(Vec::new());
        self.editing.set(None);
        self.error.set(None);
        self.draft_id.set(None);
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
        self.account.set(m.account.clone());
        self.text.set(written_text(m));
        self.tray.set(tray);
        self.error.set(None);
        self.editing.set(Some(Editing {
            at: MessageAt::of(item),
        }));
    }

    /// The tray's media, in order.
    pub fn attachments(self) -> Vec<DraftMedia> {
        self.tray
            .with(|t| t.iter().map(|i| i.media.clone()).collect())
    }

    /// The draft Send queues, under the id `id`.
    pub fn draft(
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
        self.tray.update(|t| t.retain(|i| i.n != n));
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
                    if kind == TrayKind::Picture && size <= THUMB_MAX {
                        // Drawn once its bytes are read.
                        file.read(move |bytes| {
                            let thumb = bytes.ok().map(|b| data_url(&mime, &b));
                            self.join(TrayItem { thumb, ..item });
                        });
                    } else {
                        self.join(item);
                    }
                }
                None => file.read(move |bytes| match bytes {
                    Ok(bytes) => self.keep(&name, &mime, &bytes),
                    Err(e) => self
                        .error
                        .set(Some(format!("{name} could not be read: {e}"))),
                }),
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
        rinch::clipboard::paste_image_async(move |image| {
            let png = image
                .map_err(|e| e.to_string())
                .and_then(|i| crate::social_paste::encode_png(i.width, i.height, &i.bytes));
            // The clipboard answers on a thread of its own; the picture is
            // kept back on the window's.
            rinch::run_on_main_thread(move || match png {
                Ok(png) => self.keep("Pasted picture.png", "image/png", &png),
                Err(e) => self
                    .error
                    .set(Some(format!("The picture could not be pasted: {e}"))),
            });
        });
        true
    }

    /// Keep bytes with no file behind them (pasted, or dropped from
    /// somewhere with no path) until they are sent.
    fn keep(self, name: &str, mime: &str, bytes: &[u8]) {
        let Some(commands) = crate::actions::commands() else {
            return;
        };
        match commands.keep_social_bytes(name, Some(mime), bytes) {
            Ok(media) => {
                let kind = TrayKind::of_mime(mime);
                let thumb = (kind == TrayKind::Picture && bytes.len() as u64 <= THUMB_MAX)
                    .then(|| data_url(mime, bytes));
                self.join(TrayItem {
                    n: 0,
                    media,
                    name: name.to_owned(),
                    size: Some(bytes.len() as u64),
                    kind,
                    thumb,
                });
            }
            Err(e) => self
                .error
                .set(Some(format!("{name} could not be kept: {e}"))),
        }
    }

    /// Put `item` in the tray, if its account's provider takes it.
    fn join(self, item: TrayItem) {
        if let Some(commands) = crate::actions::commands()
            && let Err(e) = fits(&commands, &self.account.get(), &item.media)
        {
            self.error.set(Some(e));
            return;
        }
        let item = self.numbered(item);
        self.error.set(None);
        self.tray.update(|t| t.push(item));
    }

    fn numbered(self, item: TrayItem) -> TrayItem {
        let n = self.next.get();
        self.next.set(n + 1);
        TrayItem { n, ..item }
    }
}

impl Default for Composer {
    fn default() -> Self {
        Self::new()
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

fn data_url(mime: &str, bytes: &[u8]) -> String {
    use base64::Engine as _;
    let data = base64::engine::general_purpose::STANDARD.encode(bytes);
    format!("data:{mime};base64,{data}")
}

#[cfg(test)]
#[path = "social_compose_tests.rs"]
mod tests;
