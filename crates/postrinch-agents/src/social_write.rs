//! The Social calls that change something here: drafts the agent writes
//! for the person (proposals, as mail's propose_message is), read markers,
//! and the person's views. Nothing here speaks for the person to others:
//! a draft goes only when the person publishes or sends it.

use postrinch_commands::Commands;
use postrinch_store::{ContentKind, SocialDraft, SocialProposal};
use serde_json::{Value, json};

use crate::social::view_id;
use crate::social_view_shape::{SocialViewShape, new_view};
use crate::view_shape::word;
use crate::views::say;

/// What a draft's `kind` may be.
const KINDS: &[(&str, ContentKind)] = &[
    ("chat", ContentKind::Chat),
    ("memo", ContentKind::Memo),
    ("article", ContentKind::Article),
];

/// The drafts of the agent's accounts, the most recently changed first.
pub(crate) fn drafts(commands: &Commands) -> Result<Value, String> {
    let drafts = commands.social_drafts().map_err(say)?;
    Ok(Value::Array(drafts.iter().map(draft).collect()))
}

/// What [`save_draft`] writes.
pub(crate) struct Written {
    pub id: Option<String>,
    pub account: Option<String>,
    pub place: Option<String>,
    pub reply_to: Option<String>,
    pub kind: Option<String>,
    pub title: Option<String>,
    pub body: Option<String>,
    pub tags: Option<Vec<String>>,
    pub reason: Option<String>,
}

/// Write a draft as `agent`'s proposal: a new one, or one it proposed
/// before that the person has not saved since. The person's own drafts,
/// and those they took over, are theirs: an agent reads them only.
pub(crate) fn save_draft(commands: &Commands, w: Written, agent: &str) -> Result<Value, String> {
    let mut kept = match w.id {
        Some(id) => {
            if w.account.is_some() || w.place.is_some() || w.reply_to.is_some() || w.kind.is_some()
            {
                return Err("A kept draft's account, place, reply and kind stay: \
                            write a new draft to change them."
                    .into());
            }
            commands
                .social_draft(&id)
                .map_err(say)?
                .ok_or_else(|| format!("There is no draft {id}."))?
        }
        None => {
            let account = w.account.ok_or("A new draft names its `account`.")?;
            let kind = match w.kind {
                Some(kind) => word("kind", &kind, KINDS)?,
                None => ContentKind::Chat,
            };
            if kind == ContentKind::Chat && w.place.is_none() {
                return Err("A message names its `place`: the channel or conversation \
                            it goes to."
                    .into());
            }
            commands
                .start_social_draft(&account, w.place.as_deref(), w.reply_to.as_deref(), kind)
                .map_err(say)?
        }
    };
    if kept.kind == ContentKind::Chat && (w.title.is_some() || w.tags.is_some()) {
        return Err("A message has no title or tags: only a memo or article does.".into());
    }
    if let Some(title) = w.title {
        kept.title = Some(title).filter(|t| !t.trim().is_empty());
    }
    if let Some(body) = w.body {
        kept.body = body;
    }
    if let Some(tags) = w.tags {
        kept.tags = tags;
    }
    // A change that gives no reason keeps the one given before.
    let reason = w
        .reason
        .or_else(|| kept.proposal.as_ref().and_then(|p| p.reason.clone()));
    let saved = commands
        .propose_social_draft(&kept, SocialProposal::new(agent, reason))
        .map_err(say)?;
    Ok(json!({
        "draft": draft(&saved),
        "note": "It is in Social › Drafts for the person to check, with your reason. \
                 Nothing is published or sent until they press Publish or Send; \
                 they may change it or discard it.",
    }))
}

/// Discard a draft this agent proposed, while the person has not taken
/// it over.
pub(crate) fn discard_draft(commands: &Commands, id: &str, agent: &str) -> Result<Value, String> {
    commands.discard_social_proposal(id, agent).map_err(say)?;
    Ok(json!({ "discarded": id }))
}

/// Mark a place read up to a message, or all of it.
pub(crate) fn mark_read(
    commands: &Commands,
    account: &str,
    place: &str,
    up_to: Option<&str>,
) -> Result<Value, String> {
    let marked = commands
        .mark_social_read(account, place, up_to)
        .map_err(say)?;
    Ok(json!({ "marked_read": marked }))
}

/// Make a view, or change one named by id or name.
pub(crate) fn save_view(
    commands: &Commands,
    view: Option<&str>,
    change: &SocialViewShape,
) -> Result<Value, String> {
    let mut saved = match view {
        Some(view) => {
            let id = view_id(commands, view)?;
            commands.social_view(&id).map_err(say)?.view
        }
        None => new_view(),
    };
    change.apply(&mut saved)?;
    let saved = commands.save_social_view(&saved).map_err(say)?;
    let entry = commands.social_view(&saved.id).map_err(say)?;
    let tally = commands.social_view_tally(&saved.id).map_err(say)?;
    Ok(crate::social_view_shape::read(&entry, &tally))
}

/// Delete one of the person's views, or put a built-in one back.
pub(crate) fn delete_view(commands: &Commands, view: &str) -> Result<Value, String> {
    let id = view_id(commands, view)?;
    commands.remove_social_view(&id).map_err(say)?;
    Ok(json!({ "deleted": id }))
}

/// A draft as an agent reads it. Its words are the person's, or an
/// agent's: no stranger's.
fn draft(d: &SocialDraft) -> Value {
    let kind = KINDS
        .iter()
        .find(|(_, k)| *k == d.kind)
        .map_or("chat", |(w, _)| *w);
    json!({
        "draft": d.id,
        "account": d.account,
        "place": d.place,
        "reply_to": d.reply_to,
        "kind": kind,
        "updated": crate::social_shape::when(d.updated),
        "title": d.title,
        "body": d.body,
        "tags": d.tags,
        "files": d.attachments.len() + usize::from(d.cover.is_some()),
        "edits": d.edits,
        "proposal": d.proposal.as_ref().map(|p| json!({
            "agent": p.agent,
            "reason": p.reason,
            "taken_over_by_the_person": p.taken_over,
        })),
    })
}
