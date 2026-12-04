//! The article and memo editor's state (docs/ofscp.md "Writing", the
//! authoring mockup's editor), shown in Social's main pane while it is
//! open: what is written, where it goes and from which account, and the
//! draft it is kept as. Its files are social_writer_files.rs's, the
//! pictures the body shows social_writer_pictures.rs's, saving, Discard
//! and Publish social_writer_draft.rs's, Preview social_writer_preview.rs's,
//! the body's form in a draft social_writer_body.rs's, and editing a post
//! already published social_writer_edit.rs's.

use std::sync::atomic::{AtomicU64, Ordering};

use postrinch_commands::SocialPlaceInfo;
use postrinch_social::DraftFileUpload;
use postrinch_store::{ContentKind, DraftMedia, PlaceRef, SocialDraft, social_account_key};
use rinch::prelude::*;

use crate::notice_board::NoticeBoard;
use crate::save_soon::save_soon;
use crate::social_compose::TrayItem;
use crate::social_compose_draft::item_of;
use crate::social_writer_body::{Numbered, as_memo, editing, stored};
use crate::social_writer_edit::PostEdit;
use crate::social_writer_places::kept_place;

/// The editor's signals. `Copy`, like the window's state.
#[derive(Clone, Copy)]
pub struct Writer {
    /// Whether it is shown, in place of the view's stream.
    pub open: Signal<bool>,
    /// An article or a memo.
    pub kind: Signal<ContentKind>,
    /// Where it goes; `None` until chosen.
    pub to: Signal<Option<PlaceRef>>,
    /// Where it last went: the draft keeps it while `to` is asked for
    /// again (switched to a kind that place doesn't take), so that ✎ New
    /// post in its view still finds it.
    pub(crate) went: Signal<Option<PlaceRef>>,
    /// The account it is written from.
    pub account: Signal<String>,
    /// The draft's id: the post's client id.
    pub draft: Signal<Option<String>>,
    /// An article's title, tags and cover. Kept while it is a memo, which
    /// has none (§5.3 *Article fields*), in case it is switched back.
    pub title: Signal<String>,
    pub tags: Signal<Vec<String>>,
    pub cover: Signal<Option<TrayItem>>,
    /// The text: an article's Markdown, its pictures placed by their
    /// tiles' numbers (social_writer_body.rs), or a memo's plain text.
    pub body: Signal<String>,
    /// The pictures an article's body has placed, and may place again
    /// (the editor's undo).
    pub pictures: Signal<Vec<TrayItem>>,
    /// The files after an article's text, or under a memo's.
    pub files: Signal<Vec<TrayItem>>,
    /// Bumped when `body` is to be put in the rich-text editor afresh.
    pub loads: Signal<u64>,
    /// Pictures read for the caret, for the editor to place: what asked
    /// for them, and each one's tile and name.
    pub placing: Signal<Vec<(u64, u64, String)>>,
    /// When the draft was last kept, in milliseconds.
    pub saved: Signal<Option<i64>>,
    /// What went wrong, in words, for the bar.
    pub error: Signal<Option<String>>,
    /// How many files are being read to join it.
    pub joining: Signal<usize>,
    /// Publish waits for the files being read.
    pub publish: Signal<bool>,
    /// Discard is asking first.
    pub discarding: Signal<bool>,
    /// Preview: the draft as readers will see it, shown in place of the
    /// editor while it is `Some` (social_writer_preview.rs).
    pub preview: Signal<Option<crate::social_post::ShownPost>>,
    /// "To ▾" is open.
    pub picking: Signal<bool>,
    /// Every place of every account, for "To ▾"; loaded while it is open.
    pub places: Signal<Vec<SocialPlaceInfo>>,
    /// The view it was opened from.
    pub from_view: Signal<String>,
    /// The drafts' files going up, shared with the composers.
    pub(crate) uploads: Signal<Vec<DraftFileUpload>>,
    /// The files the kept draft has, which are uploaded.
    pub(crate) kept: Signal<Vec<DraftMedia>>,
    /// The pictures drawn for the editor, by tile.
    pub(crate) drawn: Signal<Vec<u64>>,
    /// Changed since it was last kept.
    pub(crate) dirty: Signal<bool>,
    /// Counts changes, to save after the last.
    pub(crate) keys: Signal<u64>,
    /// Which opening this is: what was asked for one before is not
    /// wanted by the next.
    pub(crate) session: Signal<u64>,
    /// The published post being edited: the draft holds changes to it.
    pub editing: Signal<Option<PostEdit>>,
    /// Why the post being edited can no longer be, its time for edits
    /// over while it was open: what was typed stays shown, to copy, but is
    /// kept no more and can't be saved (social_writer_draft.rs).
    pub ended: Signal<Option<String>>,
    /// Where the window tells what the editor can't say in its own bar,
    /// once it has closed: that the post being edited can no longer be.
    pub(crate) notices: NoticeBoard,
}

/// Tiles' numbers, across the window: a picture's is in the name its
/// pixels are drawn under (social_writer_pictures.rs).
static NEXT_TILE: AtomicU64 = AtomicU64::new(1);

/// A tile's number, never given before.
pub fn tile_number() -> u64 {
    NEXT_TILE.fetch_add(1, Ordering::Relaxed)
}

impl Writer {
    /// An editor that hears of its uploads through `uploads`, and tells
    /// the window through `notices`.
    pub fn new(uploads: Signal<Vec<DraftFileUpload>>, notices: NoticeBoard) -> Self {
        Self {
            open: Signal::new(false),
            kind: Signal::new(ContentKind::Article),
            to: Signal::new(None),
            went: Signal::new(None),
            account: Signal::new(String::new()),
            draft: Signal::new(None),
            title: Signal::new(String::new()),
            tags: Signal::new(Vec::new()),
            cover: Signal::new(None),
            body: Signal::new(String::new()),
            pictures: Signal::new(Vec::new()),
            files: Signal::new(Vec::new()),
            loads: Signal::new(0),
            placing: Signal::new(Vec::new()),
            saved: Signal::new(None),
            error: Signal::new(None),
            joining: Signal::new(0),
            publish: Signal::new(false),
            discarding: Signal::new(false),
            preview: Signal::new(None),
            picking: Signal::new(false),
            places: Signal::new(Vec::new()),
            from_view: Signal::new(String::new()),
            uploads,
            kept: Signal::new(Vec::new()),
            drawn: Signal::new(Vec::new()),
            dirty: Signal::new(false),
            keys: Signal::new(0),
            session: Signal::new(0),
            editing: Signal::new(None),
            ended: Signal::new(None),
            notices,
        }
    }

    /// Write `draft`, an article or memo opened from the view `from`:
    /// one just started (`kept` false), or one kept already, whose files
    /// go up again where they are not up yet.
    pub fn open_draft(self, draft: SocialDraft, kept: bool, from: &str) {
        self.show(draft, kept, None, from);
    }

    /// Open `draft`, as [`Writer::open_draft`] does; with `edit`, it holds
    /// changes to that post, published already (social_writer_edit.rs):
    /// its kind and place are fixed.
    pub(crate) fn show(self, draft: SocialDraft, kept: bool, edit: Option<PostEdit>, from: &str) {
        self.close();
        let article = draft.kind == ContentKind::Article;
        let commands = crate::actions::commands();
        // Its kept bytes stay while the editor has them, also once the
        // draft no longer does (a picture taken out, then put back).
        let numbered = |(n, media): Numbered| TrayItem {
            n,
            hold: commands.as_ref().and_then(|c| c.hold_social_kept(&media)),
            ..item_of(media)
        };
        let cover = draft.cover.clone().map(|m| numbered((tile_number(), m)));
        let open = editing(&draft.body, draft.attachments, article, tile_number);
        let pictures: Vec<TrayItem> = open.pictures.into_iter().map(numbered).collect();
        let files: Vec<TrayItem> = open.files.into_iter().map(numbered).collect();
        let went = draft.place.map(|id| PlaceRef {
            account: draft.account.clone(),
            id,
        });
        // Asked for again where it doesn't take this kind; a post being
        // edited stays where it is.
        let to = match &edit {
            Some(_) => went.clone(),
            None => kept_place(&self.places.get(), went.as_ref(), draft.kind),
        };
        batch(|| {
            self.session.update(|s| *s += 1);
            self.kind.set(draft.kind);
            self.picking.set(to.is_none());
            self.to.set(to);
            self.went.set(went);
            self.account.set(draft.account);
            self.draft.set(Some(draft.id));
            self.editing.set(edit);
            self.ended.set(None);
            self.title.set(draft.title.unwrap_or_default());
            self.tags.set(draft.tags);
            self.cover.set(cover);
            self.body.set(open.body);
            self.pictures.set(pictures);
            self.files.set(files);
            self.loads.update(|n| *n += 1);
            self.saved.set(kept.then_some(draft.updated));
            self.error.set(None);
            self.joining.set(0);
            self.publish.set(false);
            self.discarding.set(false);
            self.preview.set(None);
            self.dirty.set(false);
            self.kept.set(Vec::new());
            self.from_view.set(from.to_owned());
            self.open.set(true);
        });
        if kept {
            self.kept.set(self.media());
            for media in self.media() {
                self.upload(&media);
            }
        }
        self.look_at_files();
        self.draw(self.placed_pictures());
    }

    /// Stop writing: what changed is kept first, and what was drawn for it
    /// goes. Its files still going up keep going, for the draft. Changes to
    /// a post whose time for edits is over go ([`Writer::ended`]).
    pub fn close(self) {
        if !self.open.get() {
            return;
        }
        if self.dirty.get() {
            self.save();
        }
        self.clear();
    }

    /// Shown no more, nothing kept: after Publish, or Discard.
    pub(crate) fn clear(self) {
        self.undraw();
        batch(|| {
            self.session.update(|s| *s += 1);
            self.open.set(false);
            self.draft.set(None);
            self.editing.set(None);
            self.ended.set(None);
            self.went.set(None);
            self.cover.set(None);
            self.pictures.set(Vec::new());
            self.files.set(Vec::new());
            self.placing.set(Vec::new());
            self.kept.set(Vec::new());
            self.joining.set(0);
            self.publish.set(false);
            self.discarding.set(false);
            self.preview.set(None);
            self.picking.set(false);
            self.dirty.set(false);
            self.error.set(None);
        });
    }

    /// Article or Memo. A memo takes the pictures an article's body placed
    /// under its text; the place stays when it takes the other kind, and
    /// is otherwise asked for again, the draft keeping it meanwhile, and
    /// comes back with a kind it takes.
    pub fn set_kind(self, kind: ContentKind) {
        let was = self.kind.get();
        if was == kind || self.is_editing() {
            return;
        }
        let places = self.places.get();
        // Where it last went, also while it was asked for again.
        let at = self.to.get().or_else(|| self.went.get());
        let to = kept_place(&places, at.as_ref(), kind);
        batch(|| {
            if was == ContentKind::Article {
                let numbered = |items: Vec<TrayItem>| -> Vec<Numbered> {
                    items.into_iter().map(|i| (i.n, i.media)).collect()
                };
                let (pictures, files) = (self.pictures.get(), self.files.get());
                let (text, under, _) = as_memo(
                    &self.body.get(),
                    numbered(pictures.clone()),
                    numbered(files.clone()),
                );
                let item = |(n, _): Numbered| {
                    pictures
                        .iter()
                        .chain(files.iter())
                        .find(|i| i.n == n)
                        .cloned()
                };
                self.files.set(under.into_iter().filter_map(item).collect());
                self.pictures.set(Vec::new());
                self.body.set(text);
            } else {
                self.loads.update(|n| *n += 1);
            }
            self.kind.set(kind);
            self.picking.set(to.is_none());
            self.to.set(to);
            self.error.set(None);
        });
        self.undraw();
        self.draw(self.placed_pictures());
        self.changed();
    }

    /// "To ▾" chose `place`: it goes there, from its account, and its
    /// files are uploaded for that account when it is another.
    pub fn choose(self, place: PlaceRef) {
        self.picking.set(false);
        if self.is_editing() {
            return;
        }
        self.error.set(None);
        let account = self.account.get();
        if !account.eq_ignore_ascii_case(&place.account) {
            if let Some(id) = self.draft.get() {
                crate::social_draft_uploads::stop_draft_uploads(&account, &id);
            }
            // Its files go up anew, for the other account's provider.
            self.kept.set(Vec::new());
            self.account.set(social_account_key(&place.account));
        }
        self.went.set(Some(place.clone()));
        self.to.set(Some(place));
        self.save();
    }

    /// The title was typed.
    pub fn typed_title(self, title: String) {
        if self.title.with(|t| *t != title) {
            self.title.set(title);
            self.changed();
        }
    }

    /// The text was typed: Markdown from the rich-text editor, or a
    /// memo's text.
    pub fn typed_body(self, body: String) {
        if self.body.with(|b| *b != body) {
            self.body.set(body);
            self.changed();
        }
    }

    /// "+ tag": `tag` is added, once.
    pub fn add_tag(self, tag: &str) {
        let tag = tag.trim().trim_start_matches('#').trim();
        if tag.is_empty()
            || self
                .tags
                .with(|t| t.iter().any(|t| t.eq_ignore_ascii_case(tag)))
        {
            return;
        }
        self.tags.update(|t| t.push(tag.to_owned()));
        self.changed();
    }

    /// ✕ on a tag.
    pub fn remove_tag(self, tag: &str) {
        self.tags.update(|t| t.retain(|t| t != tag));
        self.changed();
    }

    /// Something was changed: it is kept soon.
    pub(crate) fn changed(self) {
        self.dirty.set(true);
        save_soon(self.keys, move || self.save());
    }

    /// Whether a published post is being edited.
    pub fn is_editing(self) -> bool {
        self.editing.with(Option::is_some)
    }

    /// The draft as it is now; `None` before it has one.
    pub fn draft_now(self) -> Option<SocialDraft> {
        let id = self.draft.get()?;
        let editing = self.editing.with(|e| e.as_ref().map(|e| e.at.id.clone()));
        let kind = self.kind.get();
        let article = kind == ContentKind::Article;
        let numbered = |items: Vec<TrayItem>| -> Vec<Numbered> {
            items.into_iter().map(|i| (i.n, i.media)).collect()
        };
        let pictures = if article {
            numbered(self.pictures.get())
        } else {
            Vec::new()
        };
        let kept = stored(&self.body.get(), &pictures, &numbered(self.files.get()));
        let title = self.title.get();
        Some(SocialDraft {
            id,
            account: social_account_key(&self.account.get()),
            place: self.to.get().or_else(|| self.went.get()).map(|p| p.id),
            reply_to: None,
            updated: 0,
            kind,
            title: (article && !title.trim().is_empty()).then_some(title),
            body: kept.body,
            // A memo edited keeps what tags it was published with.
            tags: if article || editing.is_some() {
                self.tags.get()
            } else {
                Vec::new()
            },
            cover: self.cover.get().filter(|_| article).map(|c| c.media),
            attachments: kept.attachments,
            edits: editing,
            proposal: None,
        })
    }

    /// The files it has now: the cover, then the rest.
    pub(crate) fn media(self) -> Vec<DraftMedia> {
        self.draft_now().map(|d| media_of(&d)).unwrap_or_default()
    }

    /// The pictures the body places now, to draw.
    pub(crate) fn placed_pictures(self) -> Vec<(u64, DraftMedia)> {
        if self.kind.get() != ContentKind::Article {
            return Vec::new();
        }
        self.pictures
            .get()
            .into_iter()
            .map(|i| (i.n, i.media))
            .collect()
    }

    /// Whether the opening that was `session` is still the one shown.
    pub(crate) fn still(self, session: u64) -> bool {
        self.session.is_alive() && self.open.get() && self.session.get() == session
    }
}

/// The files a draft has: its cover, then its attachments.
pub fn media_of(draft: &SocialDraft) -> Vec<DraftMedia> {
    draft
        .cover
        .iter()
        .chain(draft.attachments.iter())
        .cloned()
        .collect()
}

/// Whether a draft holds nothing at all.
pub fn is_empty(draft: &SocialDraft) -> bool {
    draft.title.is_none()
        && draft.body.trim().is_empty()
        && draft.tags.is_empty()
        && draft.cover.is_none()
        && draft.attachments.is_empty()
}

#[cfg(test)]
#[path = "social_writer_tests.rs"]
mod tests;
