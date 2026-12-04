//! A post being written, or being sent, made the message it will be (as
//! the outbox makes it, postrinch-social's outbox/content.rs), so that
//! Preview and a post still going up show as readers will see them
//! (social_post.rs). Its files uploaded already are named by their ids;
//! those still on this computer by ids of their own that no provider's
//! could be (`draft.<n>`, `draft.cover`: a `.` is never in an id, §2.4), and
//! shown from their bytes here.

use postrinch_commands::{SocialItem, type_name};
use postrinch_render::social::{
    ATTACHMENT, RefChange, change_attachment_refs, draft_index, draft_ref,
};
use postrinch_store::{
    ContentKind, DraftMedia, SocialContent, SocialDraft, SocialMessage, social_account_key,
};
use serde_json::{Value, json};

use crate::social_media::Media;

/// The id a cover not yet uploaded is named by.
pub const DRAFT_COVER: &str = "draft.cover";

/// `draft` as the message it will be, unsent, and the files it carries
/// that are still on this computer, by the ids the message names them by.
pub fn draft_item(draft: &SocialDraft) -> (SocialItem, Vec<(String, Media)>) {
    let account = social_account_key(&draft.account);
    let kind = type_name(draft.kind);
    let content = content_of(draft);
    let mut object = json!({
        "id": draft.id,
        "clientMessageId": draft.id,
        "author": account,
        "type": kind,
    });
    write_content(&mut object, &content, draft.kind == ContentKind::Article);
    let item = SocialItem {
        message: SocialMessage {
            account: account.clone(),
            place: draft.place.clone().unwrap_or_default(),
            id: draft.id.clone(),
            author: account.clone(),
            kind: kind.to_owned(),
            created: draft.updated,
            // A draft has no place among its place's messages yet; the
            // store sets this when it keeps one.
            seq: 0,
            parent: draft.reply_to.clone(),
            deleted: false,
            mentions_me: false,
            unread: false,
            message: object,
            reactions: Vec::new(),
        },
        posted: false,
        replies: 0,
        pending: None,
        apart: false,
        newest_unread_reply: None,
        quote: None,
    };
    let drafts = draft_media(&account, &draft.id, &content);
    (item, drafts)
}

/// `item` as its reader shows it: a post still being sent says what its
/// change does, its files still here among it (as [`draft_item`]); a post
/// its provider has, as it is.
pub fn as_sent(item: &SocialItem) -> (SocialItem, Vec<(String, Media)>) {
    let mut item = item.clone();
    let Some(pending) = &item.pending else {
        return (item, Vec::new());
    };
    let Some(content) = pending.content.clone() else {
        return (item, Vec::new());
    };
    let client_id = pending.client_id.clone();
    let article = item.message.kind == type_name(ContentKind::Article);
    write_content(&mut item.message.message, &content, article);
    let drafts = draft_media(&item.message.account, &client_id, &content);
    (item, drafts)
}

/// What a draft says, as a post carries it.
fn content_of(draft: &SocialDraft) -> SocialContent {
    SocialContent {
        body: draft.body.clone(),
        title: draft.title.clone(),
        tags: draft.tags.clone(),
        cover: draft.cover.clone(),
        attachments: draft.attachments.clone(),
    }
}

/// Write `content` into a message's object as the outbox sends it: its
/// body in Markdown with its references to files uploaded named by their
/// ids, an article's title, tags and cover, and its files, the cover first
/// among them (§5.3). A file still here is listed by its draft id.
pub fn write_content(object: &mut Value, content: &SocialContent, article: bool) {
    let ids: Vec<String> = content
        .attachments
        .iter()
        .enumerate()
        .map(|(n, media)| id_of(media, &draft_id(n)))
        .collect();
    let body = change_attachment_refs(&content.body, |r| {
        match draft_index(r.id).and_then(|n| ids.get(n)) {
            Some(id) => RefChange::Name(id.clone()),
            None => RefChange::Keep,
        }
    });
    object["content"] = json!({ "mime": "text/markdown", "text": body });
    let cover = content.cover.as_ref().filter(|_| article);
    let mut listed: Vec<Value> = cover.map(|c| entry(c, DRAFT_COVER)).into_iter().collect();
    for (media, id) in content.attachments.iter().zip(&ids) {
        if !listed.iter().any(|l| l["id"].as_str() == Some(id)) {
            listed.push(entry(media, id));
        }
    }
    object["attachments"] = Value::Array(listed);
    let fields = object.as_object_mut().expect("a message is an object");
    for name in ["title", "tags", "cover"] {
        fields.remove(name);
    }
    if !article {
        return;
    }
    if !content.tags.is_empty() {
        object["tags"] = json!(content.tags);
    }
    if let Some(title) = &content.title {
        object["title"] = json!(title);
    }
    if let Some(cover) = cover {
        object["cover"] = json!(id_of(cover, DRAFT_COVER));
    }
}

/// The files of `content` still on this computer, by their draft ids, for
/// the post `client_id` of `account`.
pub fn draft_media(
    account: &str,
    client_id: &str,
    content: &SocialContent,
) -> Vec<(String, Media)> {
    let cover = content.cover.iter().map(|c| (c, DRAFT_COVER.to_owned()));
    let rest = (content.attachments.iter().enumerate()).map(|(n, m)| (m, draft_id(n)));
    cover
        .chain(rest)
        .filter_map(|(media, id)| {
            let shown = crate::social_media::draft(account, client_id, media)?;
            Some((id, shown))
        })
        .collect()
}

/// What a draft's reference names its attachment `n` by, after
/// `attachment:`.
fn draft_id(n: usize) -> String {
    draft_ref(n)[ATTACHMENT.len()..].to_owned()
}

/// The id `media` is named by: its own once uploaded, else `draft`.
fn id_of(media: &DraftMedia, draft: &str) -> String {
    match media {
        DraftMedia::Uploaded { attachment } => attachment
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or(draft)
            .to_owned(),
        DraftMedia::File { .. } | DraftMedia::Kept { .. } => draft.to_owned(),
    }
}

/// `media` as an entry of a message's `attachments`: the Attachment of
/// one uploaded, and what a body needs to place one still here.
fn entry(media: &DraftMedia, draft: &str) -> Value {
    match media {
        DraftMedia::Uploaded { attachment } => attachment.clone(),
        DraftMedia::File { .. } | DraftMedia::Kept { .. } => json!({
            "id": draft,
            "mime": media.mime(),
            "filename": media.file_name(),
        }),
    }
}

#[cfg(test)]
#[path = "social_post_draft_tests.rs"]
mod tests;
