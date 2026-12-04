//! Social answers as an agent reads them.
//!
//! Social is written by strangers as mail is (DESIGN.md "Safety"): what
//! another person or a provider wrote (a message's author, title, body,
//! tags, files and reactions, a channel's or group's name, the other person
//! in a conversation) goes under an `untrusted` key, names through
//! [`plain_name`] (docs/ofscp.md, "Agents (MCP)"). Ids, times, counts and
//! flags are Postrinch's own, as are the person's views and profile.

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

/// A message, its pending changes made.
pub(crate) fn item(item: &SocialItem) -> Value {
    let m = &item.message;
    let object = &m.message;
    let content = object.get("content").unwrap_or(&Value::Null);
    let text = content.get("text").and_then(Value::as_str).unwrap_or("");
    let mut body: String = text.chars().take(BODY_CHARS).collect();
    if body.len() < text.len() {
        body.push_str("\n[… the rest of this message is left out]");
    }
    let attachments: Vec<Value> = object
        .get("attachments")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|a| {
            json!({
                "size": a.get("size"),
                "untrusted": {
                    "name": a.get("filename").and_then(Value::as_str).map(plain_name),
                    "type": a.get("mime"),
                },
            })
        })
        .collect();
    let reactions: Vec<Value> = m
        .reactions
        .iter()
        .map(|r| json!({ "count": r.count, "mine": r.mine, "untrusted": { "reaction": r.key } }))
        .collect();
    json!({
        "account": m.account,
        "place": m.place,
        "message": m.id,
        "kind": kind(&m.kind),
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
            "title": object.get("title").and_then(Value::as_str),
            "tags": object.get("tags"),
            "format": content.get("mime").and_then(Value::as_str).unwrap_or("text/plain"),
            "body": if m.deleted { Value::Null } else { Value::String(body) },
        },
    })
}

/// A change of the person's still on its way.
fn pending(p: &SocialPending) -> Value {
    json!({ "attempts": p.attempts, "error": p.error, "refused": p.refused })
}

/// A message's kind as drafts name them (`chat`, `memo`, `article`), or
/// its type as its provider gave it, for one this version does not know.
fn kind(type_name: &str) -> Value {
    match kind_of(type_name) {
        Some(kind) => json!(kind),
        None => Value::String(type_name.to_owned()),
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
