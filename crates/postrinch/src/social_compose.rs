//! A composer's state (docs/ofscp.md "Writing", the authoring mockup's
//! composer): its text, the tray of pictures, videos and files above it,
//! the message being edited, and the draft it sends. What is kept for
//! other places is social_compose_held.rs's, files joining the tray
//! social_compose_join.rs's, their uploads social_compose_upload.rs's, and
//! the draft social_compose_draft.rs's.

use std::collections::HashMap;
use std::sync::Arc;

use postrinch_commands::{SocialItem, size_text};
use postrinch_social::DraftFileUpload;
use postrinch_store::{
    ContentKind, DraftMedia, KeptHold, PlaceRef, SocialDraft, social_account_key,
};
use rinch::prelude::*;
use serde_json::Value;

use crate::social_compose_held::Held;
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
    pub thumb: Option<Arc<str>>,
    /// Bytes pasted or dropped with no file behind them, held while the
    /// tray, or what is kept of it elsewhere, still has them: an edit of a
    /// sent message has no draft to keep them.
    pub hold: Option<KeptHold>,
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

/// Where a message being written goes.
#[derive(Debug, Clone, PartialEq)]
pub struct WriteTo {
    pub place: PlaceRef,
    /// The message a thread's composer answers.
    pub reply_to: Option<String>,
}

/// The message a composer is editing.
#[derive(Debug, Clone, PartialEq)]
pub struct Editing {
    pub at: MessageAt,
    /// Its text as sent, to tell whether the edit changed it.
    pub(crate) sent_text: String,
    /// Its files as sent, in order.
    pub(crate) sent_media: Vec<DraftMedia>,
}

/// A composer's signals. `Copy`, like the window's state; each composer
/// (the stream's, the thread's) has its own.
#[derive(Clone, Copy)]
pub struct Composer {
    /// Where it posts.
    pub to: Signal<Option<WriteTo>>,
    /// The message being written: what [`Held`] says of each.
    pub message: Signal<u64>,
    pub text: Signal<String>,
    pub tray: Signal<Vec<TrayItem>>,
    pub place: Signal<Option<WriteTo>>,
    /// The draft it is kept as, once a file joins or Send is first pressed:
    /// its id is the post's client id, so Send pressed again after a
    /// failure queues it once. None again after each send.
    pub draft: Signal<Option<String>>,
    pub editing: Signal<Option<Editing>>,
    /// Cancel was pressed on an edit that changed the message: the
    /// composer asks whether to drop the change (ui/social_stop_edit.rs).
    pub stopping: Signal<bool>,
    pub joining: Signal<usize>,
    pub(crate) send: Signal<bool>,
    /// How many pastes the clipboard hasn't answered yet.
    pub(crate) pasting: Signal<usize>,
    pub error: Signal<Option<String>>,
    /// What was being written before ✎.
    pub(crate) before: Signal<Option<Box<Held>>>,
    /// Files are being dragged over its pane.
    pub dragging: Signal<bool>,
    /// What it writes for: a view's tab, or a thread
    /// (social_compose_held.rs), and what is kept for the others.
    pub(crate) key: Signal<String>,
    pub(crate) elsewhere: Signal<HashMap<String, Held>>,
    /// Messages whose Send waited for files that are in now: the window
    /// sends them (social_write.rs).
    pub(crate) due: Signal<Vec<u64>>,
    /// The drafts' files going up, up and failed, of every composer.
    pub(crate) uploads: Signal<Vec<DraftFileUpload>>,
    /// Counts changes of the text, to save the draft after the last.
    pub(crate) keys: Signal<u64>,
    /// The places whose draft has been looked for, by what was written for.
    pub(crate) resumed: Signal<Vec<(String, WriteTo)>>,
    /// What was being written for a thread or view's tab when a draft from
    /// Drafts took its place, kept as its own draft: by what it was
    /// written for, its draft's id. It comes back once that draft goes.
    pub(crate) parked: Signal<Vec<(String, String)>>,
    /// The next message's or tray item's number.
    next: Signal<u64>,
    /// Asks the text box to take the keys, each time it changes.
    pub focus: Signal<u64>,
}

impl Composer {
    /// A composer that hears of its uploads through `uploads`.
    pub fn new(uploads: Signal<Vec<DraftFileUpload>>) -> Self {
        Self {
            to: Signal::new(None),
            message: Signal::new(0),
            text: Signal::new(String::new()),
            tray: Signal::new(Vec::new()),
            place: Signal::new(None),
            draft: Signal::new(None),
            editing: Signal::new(None),
            stopping: Signal::new(false),
            joining: Signal::new(0),
            send: Signal::new(false),
            pasting: Signal::new(0),
            error: Signal::new(None),
            before: Signal::new(None),
            dragging: Signal::new(false),
            key: Signal::new(String::new()),
            elsewhere: Signal::new(HashMap::new()),
            due: Signal::new(Vec::new()),
            uploads,
            keys: Signal::new(0),
            resumed: Signal::new(Vec::new()),
            parked: Signal::new(Vec::new()),
            next: Signal::new(1),
            focus: Signal::new(0),
        }
    }

    /// Cancel, editing: what was being written before comes back.
    pub fn clear(self) {
        self.stopping.set(false);
        self.done(self.message.get());
    }

    /// Cancel (or Escape) on an edit: stop at once when nothing was
    /// changed, else ask first.
    pub fn cancel_edit(self) {
        if self.editing.with(Option::is_none) {
            return;
        }
        if self.edit_changed() {
            self.stopping.set(true);
        } else {
            self.clear();
        }
    }

    /// Keep editing, the question answered.
    pub fn keep_editing(self) {
        self.stopping.set(false);
    }

    /// Whether the message being edited differs from it as sent: its
    /// text (as sending trims it), its files, or files still joining.
    pub fn edit_changed(self) -> bool {
        self.editing.with(|editing| {
            let Some(e) = editing else {
                return false;
            };
            let text = self.text.with(|t| t.trim() != e.sent_text.trim());
            let files = self
                .tray
                .with(|tray| !tray.iter().map(|i| &i.media).eq(e.sent_media.iter()));
            text || files || self.joining.get() > 0
        })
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
        // Its text too, typed since it was last saved.
        self.keep_draft(self.message.get());
        let before = match self.before.get() {
            // ✎ on another message while editing one.
            Some(before) if self.editing.get().is_some() => before,
            _ => Box::new(self.held()),
        };
        let editing = Editing {
            at,
            sent_text: text.clone(),
            sent_media: tray.iter().map(|i| i.media.clone()).collect(),
        };
        self.stopping.set(false);
        self.put(Held {
            text,
            tray,
            editing: Some(editing),
            before: Some(before),
            ..self.fresh()
        });
    }

    /// ✕ on a tile.
    pub fn remove(self, n: u64) {
        let Some(item) = self.tray.with(|t| t.iter().find(|i| i.n == n).cloned()) else {
            return;
        };
        self.tray.update(|t| t.retain(|i| i.n != n));
        self.send.set(false);
        let message = self.message.get();
        self.taken_out(message, &item.media);
        self.unpin(message);
    }

    pub(crate) fn numbered(self, item: TrayItem) -> TrayItem {
        TrayItem {
            n: self.number(),
            ..item
        }
    }

    /// The next number, for a message or a tray item.
    pub(crate) fn number(self) -> u64 {
        let n = self.next.get();
        self.next.set(n + 1);
        n
    }
}

/// Whether there is something to send: words, or a file.
pub fn sendable(text: &str, files: usize) -> bool {
    !text.trim().is_empty() || files > 0
}

/// The draft a composer sends: its text trimmed, its files in order.
pub fn draft_of(
    id: &str,
    to: &WriteTo,
    kind: ContentKind,
    text: &str,
    attachments: Vec<DraftMedia>,
) -> SocialDraft {
    SocialDraft {
        id: id.to_owned(),
        account: social_account_key(&to.place.account),
        place: Some(to.place.id.clone()),
        reply_to: to.reply_to.clone(),
        updated: 0,
        kind,
        title: None,
        body: text.trim().to_owned(),
        tags: Vec::new(),
        cover: None,
        attachments,
        edits: None,
        proposal: None,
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
        hold: None,
        media: DraftMedia::Uploaded { attachment },
    }
}

#[cfg(test)]
#[path = "social_compose_tests.rs"]
mod tests;
