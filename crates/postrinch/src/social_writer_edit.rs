//! Editing a published article or memo (docs/ofscp.md "Writing", the
//! authoring mockup's "Editing a published article"): ✎ on the person's own
//! post opens it in the same editor, its kind and place fixed. Changes are
//! kept as they are typed, in a draft of their own that names the post
//! ([`postrinch_store::SocialDraft::edits`]), so that ✎ on it brings them
//! back, also after the window was closed; files added upload as they are
//! added, as a new post's do. Readers see the changes only once Save
//! sends them as an edit (§7.1 *Editing*, through the outbox), which takes
//! the draft and its uploads; Discard changes deletes the draft and leaves
//! the post as published. Drafts does not list them: they are the post's,
//! not something new being written.
//!
//! The draft names the post's files as a new post's does: those already up
//! are its own (`DraftMedia::Uploaded`), drawn from their provider
//! (social_writer_posted.rs).

use postrinch_commands::{CommandError, SocialItem};
use postrinch_render::social::{ATTACHMENT, RefChange, change_attachment_refs, draft_ref};
use postrinch_store::{ContentKind, DraftMedia, SocialContent, SocialMessage};
use serde_json::Value;

use crate::notice_object::Object;
use crate::social_said::said_command;
use crate::social_stream::MessageAt;
use crate::social_stream_shown::written_text;
use crate::state::State;

/// The post the editor is editing.
#[derive(Debug, Clone, PartialEq)]
pub struct PostEdit {
    pub at: MessageAt,
    /// The message as it was when ✎ was pressed: its files are drawn from
    /// its provider (social_writer_posted.rs).
    pub message: SocialMessage,
}

/// The kind of post a message's `type` is, if it is one the editor edits.
pub fn post_kind(kind: &str) -> Option<ContentKind> {
    match kind {
        "article" => Some(ContentKind::Article),
        "memo" => Some(ContentKind::Memo),
        _ => None,
    }
}

/// `item`, an article or memo, as the editor opens it to edit: its kind,
/// and what an edit still on its way makes it, else what its provider
/// has. Its body names its files as a draft does (`attachment:draft.<n>`,
/// by their place among its attachments), so that the editor places them
/// and the outbox names them by their ids again. `None` for what is not a
/// post.
pub fn edit_content(item: &SocialItem) -> Option<(ContentKind, SocialContent)> {
    let m = &item.message;
    let kind = post_kind(&m.kind)?;
    let content = match item.pending.as_ref().and_then(|p| p.content.clone()) {
        Some(pending) => pending,
        None => published(m, kind),
    };
    Some((kind, content))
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

impl State {
    /// ✎ on the person's own article or memo: it opens in the editor, with
    /// the changes kept for it, if any; else as it is now. What is open in
    /// the editor is kept first, so that the changes found are the latest
    /// (✎ again on the post being edited) and none are started twice.
    pub fn edit_social_post(self, item: &SocialItem) {
        self.social.stream.menu.set(None);
        let writer = self.social.writer;
        writer.close();
        let from = self.social.open.get();
        let at = MessageAt::of(item);
        let edit = PostEdit {
            at: at.clone(),
            message: item.message.clone(),
        };
        let Some(commands) = crate::actions::commands() else {
            return;
        };
        let attempt = self.error.start(
            "edit a post",
            Object::place(&at.account, &at.place).part(&at.id),
        );
        let kept = commands.social_edit_draft(&at.account, &at.place, &at.id);
        let Some(kept) = attempt.ended(kept) else {
            return;
        };
        if let Some(draft) = kept {
            writer.show(draft, true, Some(edit), &from);
            return;
        }
        let Some((_, content)) = edit_content(item) else {
            return;
        };
        let attempt = self.error.start(
            "edit a post",
            Object::place(&at.account, &at.place).part(&at.id),
        );
        let started = commands.start_social_edit(&at.account, &at.place, &at.id, content);
        if let Some(draft) = attempt.ended(started) {
            writer.show(draft, false, Some(edit), &from);
        }
    }

    /// Save, editing: the changes are kept as they are, then queued as the
    /// post's edit, its files up already going with it, and the editor
    /// closes.
    pub(crate) fn save_post_edit(self) {
        let writer = self.social.writer;
        let Some(commands) = crate::actions::commands() else {
            return;
        };
        // Kept first, so what was taken out stops going up.
        writer.save();
        if writer.ended.with(Option::is_some) {
            return;
        }
        let Some(draft) = writer.draft_now() else {
            return;
        };
        match commands.send_social_edit(&draft) {
            Ok(_) => {
                writer.clear();
                self.queued_social(&draft.account);
            }
            Err(CommandError::EditsOver(why)) => writer.edits_over(&draft, &why),
            Err(e) => writer.error.set(Some(said_command(&e))),
        }
    }
}

#[cfg(test)]
#[path = "social_writer_edit_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "social_writer_edit_fake_tests.rs"]
mod fake_tests;
