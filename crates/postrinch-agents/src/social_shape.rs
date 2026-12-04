//! Social answers as an agent reads them.
//!
//! Social is written by strangers as mail is (DESIGN.md "Safety"): what
//! another person or a provider wrote (a message's author, title, body,
//! tags, files and reactions, a channel's or group's name, the other person
//! in a conversation) goes under an `untrusted` key, names through
//! [`plain_name`] (docs/ofscp.md, "Agents (MCP)"). Times, counts and flags
//! are Postrinch's own, as are the person's views and profile. Ids of
//! places, groups and messages are their providers' and stay outside, as
//! the handles the other calls take back: an agent passes them on and
//! reads nothing in them.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use postrinch_commands::{
    SocialAccountInfo, SocialConversation, SocialCursor, SocialItem, SocialPending,
    SocialPlaceInfo, SocialViewEntry, SocialViewTally, kind_of,
};
use postrinch_model::plain_name;
use serde_json::{Value, json};

/// The most body text one message carries, in chars.
const BODY_CHARS: usize = 100_000;
/// The most of a title or summary, in chars.
const TITLE_CHARS: usize = 1_000;
/// The most of a name, tag, type or reaction, in chars.
const NAME_CHARS: usize = 200;
/// The most tags or files one message lists.
const MAX_LISTED: usize = 100;

/// A social account, with the person's own profile.
pub(crate) fn account(info: &SocialAccountInfo) -> Value {
    json!({
        "account": info.actor,
        "state": info.state,
        "display_name": info.display_name,
        "bio": info.bio,
        "pending": info.pending.as_ref().map(pending),
    })
}

/// A view, as Social's sidebar lists it, with its counts.
pub(crate) fn view(entry: &SocialViewEntry, tally: &SocialViewTally) -> Value {
    let v = &entry.view;
    json!({
        "view": v.id,
        "name": v.name,
        "built_in": entry.built_in,
        "places": v.places,
        "groups": v.groups,
        "kinds": v.filters.kinds,
        "search": v.filters.search,
        "read_as": v.read_as,
        "count": v.count,
        "unread": tally.unread,
        "mentions": tally.mentions,
    })
}

/// A channel or private conversation.
pub(crate) fn place(info: &SocialPlaceInfo) -> Value {
    let p = &info.place;
    json!({
        "account": p.account,
        "place": p.id,
        "kind": p.kind,
        "group": p.group,
        "followed": p.followed,
        "muted": p.muted,
        "unread": info.unread,
        "mentions": info.mentions,
        "may_post": info.may_post,
        "may_reply": info.may_reply,
        "may_react": info.may_react,
        "pending": info.pending.as_ref().map(pending),
        "untrusted": {
            "name": plain_name(&info.name),
            "group_name": info.group_name.as_deref().map(plain_name),
        },
    })
}

/// A private conversation, with how its last message starts.
pub(crate) fn conversation(c: &SocialConversation) -> Value {
    let mut out = place(&c.place);
    out["last"] = match &c.last {
        Some(last) => json!({
            "at": when(last.at),
            "mine": last.mine,
            "deleted": last.deleted,
            "files": last.files,
            "untrusted": { "text": last.text },
        }),
        None => Value::Null,
    };
    out
}

/// A message, its pending changes made. A deleted one keeps only who
/// wrote it.
pub(crate) fn item(item: &SocialItem) -> Value {
    let m = &item.message;
    let object = &m.message;
    let content = object.get("content").unwrap_or(&Value::Null);
    let text = |field: &str| object.get(field).and_then(Value::as_str);
    let (title, summary, tags, body, attachments, reactions) = if m.deleted {
        (None, None, Vec::new(), None, Vec::new(), Vec::new())
    } else {
        let body = content.get("text").and_then(Value::as_str).unwrap_or("");
        (
            text("title").map(|t| capped(t, TITLE_CHARS)),
            text("summary").map(|t| capped(t, TITLE_CHARS)),
            tags(object),
            Some(capped(body, BODY_CHARS)),
            attachments(object),
            m.reactions
                .iter()
                .map(|r| json!({ "count": r.count, "mine": r.mine, "untrusted": { "reaction": capped(&r.key, NAME_CHARS) } }))
                .collect(),
        )
    };
    let (kind, type_name) = kind(&m.kind);
    json!({
        "account": m.account,
        "place": m.place,
        "message": m.id,
        "kind": kind,
        "created": when(m.created),
        "reply_to": m.parent,
        "replies": item.replies,
        "unread": m.unread,
        "mentions_me": m.mentions_me,
        "deleted": m.deleted,
        // A post still being sent has its client id for its id: it can't
        // be answered yet.
        "posted": item.posted,
        "pending": item.pending.as_ref().map(pending),
        "reactions": reactions,
        "attachments": attachments,
        "untrusted": {
            "author": plain_name(&m.author),
            "type": type_name,
            "title": title,
            "summary": summary,
            "tags": tags,
            "format": content.get("mime").and_then(Value::as_str).map(|f| capped(f, NAME_CHARS)),
            "body": body,
        },
    })
}

/// A message's files: their sizes, and what their senders called them.
fn attachments(object: &Value) -> Vec<Value> {
    object
        .get("attachments")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .take(MAX_LISTED)
        .map(|a| {
            let said = |field: &str| a.get(field).and_then(Value::as_str);
            json!({
                "size": a.get("size").and_then(Value::as_u64),
                "untrusted": {
                    "name": said("filename").map(|n| plain_name(&capped(n, NAME_CHARS))),
                    "type": said("mime").map(|t| capped(t, NAME_CHARS)),
                },
            })
        })
        .collect()
}

/// A message's tags, as text.
fn tags(object: &Value) -> Vec<String> {
    object
        .get("tags")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .take(MAX_LISTED)
        .map(|t| capped(t, NAME_CHARS))
        .collect()
}

/// `text`, cut to `chars` and saying so.
fn capped(text: &str, chars: usize) -> String {
    let mut out: String = text.chars().take(chars).collect();
    if out.len() < text.len() {
        out.push_str(" [… the rest is left out]");
    }
    out
}

/// A change of the person's still on its way. Why it failed can quote a
/// provider's own words.
fn pending(p: &SocialPending) -> Value {
    json!({
        "attempts": p.attempts,
        "failed": p.error.is_some(),
        "refused": p.refused,
        "untrusted": { "error": p.error.as_deref().map(|e| capped(e, TITLE_CHARS)) },
    })
}

/// A message's kind as drafts name them (`chat`, `memo`, `article`), or
/// `other` for a type this version does not know, with that type as its
/// provider gave it.
fn kind(type_name: &str) -> (Value, Option<String>) {
    match kind_of(type_name) {
        Some(kind) => (json!(kind), None),
        None => (json!("other"), Some(capped(type_name, NAME_CHARS))),
    }
}

/// Where the page after this one starts, as `before` takes it back.
pub(crate) fn cursor_text(cursor: &SocialCursor) -> String {
    URL_SAFE_NO_PAD.encode(serde_json::to_vec(cursor).expect("a cursor serializes"))
}

/// A `before` an agent gave back.
pub(crate) fn cursor_of(text: &str) -> Result<SocialCursor, String> {
    URL_SAFE_NO_PAD
        .decode(text.trim())
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .ok_or_else(|| "`before` is not an `older` a page gave.".to_owned())
}

/// A moment in milliseconds, in RFC 3339, UTC.
pub(crate) fn when(millis: i64) -> String {
    jiff::Timestamp::from_millisecond(millis).map_or_else(|_| String::new(), |t| t.to_string())
}
