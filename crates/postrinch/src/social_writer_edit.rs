//! Editing a published article or memo (docs/ofscp.md "Writing", the
//! authoring mockup's "Editing a published article"): ✎ on the person's own
//! post opens it in the same editor, its kind and place fixed. Changes are
//! kept as they are typed, for as long as the window is open, but readers
//! see them only once Save sends them as an edit (§7.1 *Editing*, through
//! the outbox); Discard changes leaves it as published.
//!
//! An edit is no draft: nothing of it is kept in the store until Save
//! queues it, as with a chat message edited in a composer. Its files
//! already up are the post's own (`DraftMedia::Uploaded`); those added are
//! uploaded by the outbox with the edit, and pasted bytes are held while
//! the kept changes name them.

use std::collections::HashMap;

use postrinch_commands::SocialItem;
use postrinch_render::social::{ATTACHMENT, RefChange, change_attachment_refs, draft_ref};
use postrinch_store::{
    ContentKind, DraftMedia, KeptHold, SocialContent, SocialDraft, SocialMessage,
    social_account_key,
};
use serde_json::Value;

use crate::social_said::said_command;
use crate::social_stream::MessageAt;
use crate::social_stream_shown::written_text;
use crate::social_writer::{Writer, media_of};
use crate::state::State;

/// The post the editor is editing.
#[derive(Debug, Clone, PartialEq)]
pub struct PostEdit {
    pub at: MessageAt,
    /// The message as it was when ✎ was pressed: its files are drawn from
    /// its provider (social_writer_posted.rs).
    pub message: SocialMessage,
}

/// Changes to a post, kept while the window is open.
#[derive(Debug, Clone, PartialEq)]
pub struct KeptEdit {
    pub draft: SocialDraft,
    /// When they were kept, in milliseconds.
    pub saved: i64,
    /// The pasted bytes the changes name, held while they are kept.
    holds: Vec<KeptHold>,
}

/// The changes kept, by post ([`edit_key`]), while the window is open.
pub type KeptEdits = HashMap<String, KeptEdit>;

/// What the changes kept for the post `at` are filed under.
pub fn edit_key(at: &MessageAt) -> String {
    format!("{}|{}|{}", social_account_key(&at.account), at.place, at.id)
}

/// The kind of post a message's `type` is, if it is one the editor edits.
pub fn post_kind(kind: &str) -> Option<ContentKind> {
    match kind {
        "article" => Some(ContentKind::Article),
        "memo" => Some(ContentKind::Memo),
        _ => None,
    }
}

/// `item`, an article or memo, as the editor opens it to edit: what an
/// edit still on its way makes it, else what its provider has. Its body
/// names its files as a draft does (`attachment:draft.<n>`, by their
/// place among its attachments), so that the editor places them and the
/// outbox names them by their ids again. `None` for what is not a post.
pub fn edit_draft(item: &SocialItem) -> Option<SocialDraft> {
    let m = &item.message;
    let kind = post_kind(&m.kind)?;
    let content = match item.pending.as_ref().and_then(|p| p.content.clone()) {
        Some(pending) => pending,
        None => published(m, kind),
    };
    Some(SocialDraft {
        id: m.id.clone(),
        account: social_account_key(&m.account),
        place: Some(m.place.clone()),
        reply_to: None,
        updated: m.created,
        kind,
        title: content.title,
        body: content.body,
        tags: content.tags,
        cover: content.cover,
        attachments: content.attachments,
    })
}

/// What message `m`, a `kind`, says, as content to change.
fn published(m: &SocialMessage, kind: ContentKind) -> SocialContent {
    let object = &m.message;
    let article = kind == ContentKind::Article;
    let mut listed: Vec<(String, Value)> = Vec::new();
    let attachments = object.get("attachments").and_then(Value::as_array);
    for a in attachments.into_iter().flatten() {
        if let Some(id) = a.get("id").and_then(Value::as_str)
            && !listed.iter().any(|(seen, _)| seen == id)
        {
            listed.push((id.to_owned(), a.clone()));
        }
    }
    let text = written_text(m);
    let cover_id = object
        .get("cover")
        .and_then(Value::as_str)
        .filter(|_| article);
    let mut named: Vec<String> = Vec::new();
    if article {
        change_attachment_refs(&text, |r| {
            named.push(r.id.to_owned());
            RefChange::Keep
        });
    }
    // The cover is apart, unless the body shows it too.
    let files: Vec<(String, Value)> = listed
        .iter()
        .filter(|(id, _)| Some(id.as_str()) != cover_id || named.contains(id))
        .cloned()
        .collect();
    let body = if article {
        change_attachment_refs(&text, |r| {
            match files.iter().position(|(id, _)| id == r.id) {
                Some(at) => RefChange::Name(draft_ref(at)[ATTACHMENT.len()..].to_owned()),
                None => RefChange::Keep,
            }
        })
    } else {
        text
    };
    let uploaded = |attachment: Value| DraftMedia::Uploaded { attachment };
    let tags = object.get("tags").and_then(Value::as_array);
    SocialContent {
        body,
        title: object
            .get("title")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .filter(|_| article),
        tags: tags
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect(),
        cover: cover_id
            .and_then(|c| listed.iter().find(|(id, _)| id == c))
            .map(|(_, a)| uploaded(a.clone())),
        attachments: files.into_iter().map(|(_, a)| uploaded(a)).collect(),
    }
}

impl Writer {
    /// ✎ on the person's own article or memo, `item`, in the view `from`:
    /// it opens to be edited, with the changes kept for it, if any.
    pub fn open_edit(self, item: &SocialItem, from: &str) {
        let at = MessageAt::of(item);
        let kept = self.edits.with(|e| e.get(&edit_key(&at)).cloned());
        let draft = match &kept {
            Some(kept) => kept.draft.clone(),
            None => match edit_draft(item) {
                Some(draft) => draft,
                None => return,
            },
        };
        let edit = PostEdit {
            at,
            message: item.message.clone(),
        };
        self.show(draft, false, Some(edit), from);
        self.saved.set(kept.map(|k| k.saved));
    }

    /// Whether a published post is being edited.
    pub fn is_editing(self) -> bool {
        self.editing.with(Option::is_some)
    }

    /// Keep the changes `draft` holds, for as long as the window is open.
    pub(crate) fn keep_edit(self, draft: SocialDraft) {
        let Some(edit) = self.editing.get() else {
            return;
        };
        let named = media_of(&draft);
        let holds = self
            .cover
            .get()
            .into_iter()
            .chain(self.pictures.get())
            .chain(self.files.get())
            .filter(|i| named.contains(&i.media))
            .filter_map(|i| i.hold)
            .collect();
        let saved = jiff::Timestamp::now().as_millisecond();
        let kept = KeptEdit {
            draft,
            saved,
            holds,
        };
        self.dirty.set(false);
        self.edits.update(|e| {
            e.insert(edit_key(&edit.at), kept);
        });
        self.saved.set(Some(saved));
    }

    /// Forget the changes kept for the post `at`.
    pub(crate) fn forget_edit(self, at: &MessageAt) {
        self.edits.update(|e| {
            e.remove(&edit_key(at));
        });
    }
}

impl State {
    /// Save, editing: the post's new content is queued as an edit, and the
    /// editor closes. Its added files go up with it.
    pub(crate) fn save_post_edit(self) {
        let writer = self.social.writer;
        let Some(edit) = writer.editing.get() else {
            return;
        };
        let Some(commands) = crate::actions::commands() else {
            return;
        };
        let Some(draft) = writer.draft_now() else {
            return;
        };
        let content = SocialContent {
            body: draft.body,
            title: draft.title,
            tags: draft.tags,
            cover: draft.cover,
            attachments: draft.attachments,
        };
        let at = &edit.at;
        match commands.edit_social_message(&at.account, &at.place, &at.id, &content) {
            Ok(_) => {
                writer.forget_edit(at);
                writer.clear();
                self.queued_social(&at.account);
            }
            Err(e) => writer.error.set(Some(said_command(&e))),
        }
    }

    /// ✎ on the person's own article or memo: it opens in the editor.
    pub fn edit_social_post(self, item: &SocialItem) {
        self.social.stream.menu.set(None);
        let from = self.social.open.get();
        self.social.writer.open_edit(item, &from);
    }
}

#[cfg(test)]
#[path = "social_writer_edit_tests.rs"]
mod tests;
