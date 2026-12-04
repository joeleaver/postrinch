//! A provider's message as the store keeps it: its scalars, its reactions
//! summed, the text search finds it by, and whether it mentions the
//! person.

use std::collections::HashMap;

use postrinch_ofscp::ofscp_core::wire::{
    DmConversation, Message, Reaction, ReferenceKind, TimelineItem,
};
use postrinch_ofscp::ofscp_core::{Actor, Authority};
use postrinch_render::social::{Attachment, Body, Options, render};
use postrinch_store::{Mark, ReactionSum, SocialMessage, social_account_key};

use crate::live::held_at;
use crate::uris::dm_message_url;

/// Who reads a place, and where it is: what a message is kept against.
pub(crate) struct Reader<'a> {
    /// The account's actor.
    pub account: &'a Actor,
    /// The place's id (a channel URI, or a dmId).
    pub place: &'a str,
    /// The provider hosting the place: home, for a conversation.
    pub host: &'a Authority,
}

/// A message to keep, with the text search finds it by.
pub(crate) struct Kept {
    pub message: SocialMessage,
    pub search_text: String,
}

/// A message as one provider holds it, with the reactions it gave for it.
pub(crate) struct Held {
    /// The provider holding it: the place's host, except in a
    /// conversation, where each message lives with its recipient (§7.4).
    pub holder: Authority,
    pub message: Message,
    pub reactions: Vec<Reaction>,
}

/// One provider's page of messages, each with the reactions the page
/// carries for it (§7.2: reactions are items of the page too), oldest
/// first. `items` are newest first, as pages are (§7.2), and those made in
/// one instant stay in the order the page gave them.
pub(crate) fn held_by(holder: &Authority, items: Vec<TimelineItem>) -> Vec<Held> {
    let mut messages = Vec::new();
    let mut reactions: HashMap<String, Vec<Reaction>> = HashMap::new();
    for item in items {
        match item {
            TimelineItem::Message(message) => messages.push(*message),
            // A reaction is kept with its message, by the provider holding
            // it (§7.1 *Reactions*): one naming another provider is on no
            // message of this page.
            TimelineItem::Reaction(reaction)
                if reaction
                    .reference
                    .provider
                    .as_ref()
                    .is_none_or(|p| p == holder) =>
            {
                reactions
                    .entry(reaction.reference.id.to_string())
                    .or_default()
                    .push(*reaction);
            }
            TimelineItem::Reaction(_) => {}
        }
    }
    let mut held: Vec<Held> = messages
        .into_iter()
        .rev()
        .map(|message| Held {
            holder: holder.clone(),
            reactions: reactions.remove(message.id.as_str()).unwrap_or_default(),
            message,
        })
        .collect();
    in_order(&mut held);
    held
}

/// Put messages, perhaps from two providers, oldest first (§7.4: a
/// conversation is merged by `createdAt`). Each provider's, given oldest
/// first, stay in its order where they were made in one instant: its
/// timeline's order says which came first, and their ids do not ("10"
/// sorts before "9" as text).
pub(crate) fn in_order(held: &mut [Held]) {
    // A stable sort: ties keep the order they were given in.
    held.sort_by(|a, b| {
        a.message
            .created_at
            .cmp(&b.message.created_at)
            .then_with(|| a.holder.cmp(&b.holder))
    });
}

/// The messages of a page as kept, oldest first, for
/// [`Store::order_social_ties`](postrinch_store::Store::order_social_ties).
pub(crate) fn page_order(kept: &[Kept]) -> Vec<(i64, String)> {
    kept.iter()
        .map(|k| (k.message.created, k.message.id.clone()))
        .collect()
}

/// [`page_order`] of each provider's page among `held`, kept as `kept`
/// (one for each), with the provider. A page gives the order of its own
/// provider's messages alone: in a conversation held by two (§7.4), which
/// of two messages of one instant held apart came first is what they were
/// kept in, live, and not which provider holds each.
pub(crate) fn page_orders(held: &[Held], kept: &[Kept]) -> Vec<(Authority, Vec<(i64, String)>)> {
    let mut pages: Vec<(Authority, Vec<(i64, String)>)> = Vec::new();
    for (h, k) in held.iter().zip(kept) {
        let at = (k.message.created, k.message.id.clone());
        match pages.iter_mut().find(|(holder, _)| *holder == h.holder) {
            Some((_, page)) => page.push(at),
            None => pages.push((h.holder.clone(), vec![at])),
        }
    }
    pages
}

/// Whether the message kept as `id`, in a place kept against `host`, is
/// `holder`'s: of the timeline a page of `holder`'s is of
/// ([`Store::order_social_ties`](postrinch_store::Store::order_social_ties)).
pub(crate) fn of_holder<'a>(
    host: &'a Authority,
    holder: &'a Authority,
) -> impl Fn(&str) -> bool + 'a {
    move |id| held_at(host, id) == *holder
}

/// The id `holder`'s message `id` is kept under in `reader`'s place. Ids
/// are unique only at the provider that gave them (§2.2): a message the
/// place's host holds keeps its own, and one of a conversation held at the
/// other person's provider is kept under its URL there.
pub(crate) fn kept_id(reader: &Reader, holder: &Authority, id: &str) -> String {
    if holder == reader.host {
        id.to_owned()
    } else {
        dm_message_url(holder, reader.place, id)
    }
}

/// The messages among `items`, a page's of `holder`, in their order.
pub(crate) fn marks(reader: &Reader, holder: &Authority, items: &[TimelineItem]) -> Vec<Mark> {
    items
        .iter()
        .filter_map(|item| match item {
            TimelineItem::Message(message) => Some(Mark {
                at: message.created_at.as_millisecond(),
                id: kept_id(reader, holder, message.id.as_str()),
            }),
            TimelineItem::Reaction(_) => None,
        })
        .collect()
}

/// The provider holding a private message of `conversation` written by
/// `author`: its recipient's home, the participant who is not its author
/// (§7.4). It is derived, not taken from whichever provider served the
/// copy. `None` when `author` is not a participant.
pub(crate) fn dm_holder(conversation: &DmConversation, author: &Actor) -> Option<Authority> {
    let [a, b] = &conversation.participants;
    let recipient = if a == author {
        b
    } else if b == author {
        a
    } else {
        return None;
    };
    Some(recipient.domain().clone())
}

/// `held` as `reader` keeps it, `unread` if it is new here.
pub(crate) fn keep(reader: &Reader, held: &Held, unread: bool) -> Kept {
    let Held {
        holder,
        message,
        reactions,
    } = held;
    let me = social_account_key(&reader.account.to_string());
    // A bare `@handle` names a user of the provider holding the message.
    let (mentioned, text) = read_body(holder, message);
    let author = message.author.to_string();
    let mut search_text = author.clone();
    for part in [message.title.as_deref(), message.summary.as_deref()]
        .into_iter()
        .flatten()
    {
        search_text.push('\n');
        search_text.push_str(part);
    }
    if let Some(tags) = &message.tags {
        search_text.push('\n');
        search_text.push_str(&tags.join(" "));
    }
    if !text.is_empty() {
        search_text.push('\n');
        search_text.push_str(&text);
    }
    let kind = serde_json::to_value(&message.kind)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_default();
    let parent = message
        .reference
        .as_ref()
        .filter(|r| r.kind == ReferenceKind::Reply)
        // A parent is named by (provider, id): the reference's provider
        // when it names one, else the provider holding this reply (§5.3).
        .map(|r| kept_id(reader, r.provider.as_ref().unwrap_or(holder), r.id.as_str()));
    let kept = SocialMessage {
        account: reader.account.to_string(),
        place: reader.place.to_owned(),
        id: kept_id(reader, holder, message.id.as_str()),
        author,
        kind,
        created: message.created_at.as_millisecond(),
        // The store says where it comes among those of its instant.
        seq: 0,
        parent,
        deleted: message.deleted_at.is_some(),
        mentions_me: mentioned.contains(&me),
        unread,
        message: serde_json::to_value(message).expect("a wire message always serializes"),
        reactions: sum(reactions, &me),
    };
    Kept {
        message: kept,
        search_text,
    }
}

/// The people a message's body marks as mentioned (lower-cased actors),
/// by the spec's mention syntax as rendering reads it, and its text as
/// its reader sees it. A tombstone has neither.
fn read_body(host: &Authority, message: &Message) -> (Vec<String>, String) {
    let Some(content) = &message.content else {
        return (Vec::new(), String::new());
    };
    let attachments: Vec<Attachment> = message
        .attachments
        .iter()
        .map(|a| Attachment {
            id: a.id.as_str(),
            mime: &a.mime,
            name: a.filename.as_deref(),
            picture: None,
        })
        .collect();
    let listed: Option<Vec<String>> = message
        .mentions
        .as_ref()
        .map(|m| m.iter().map(ToString::to_string).collect());
    let domain = host.to_string();
    let body = Body {
        mime: &content.mime,
        text: &content.text,
        attachments: &attachments,
        mentions: listed.as_deref(),
        domain: &domain,
    };
    let rendered = render(&body, Options::default());
    let text = rinch_html::text(&rendered.html).visible;
    (rendered.mentions, text)
}

/// Reactions summed by key, in the order each key was first given.
fn sum(reactions: &[Reaction], me: &str) -> Vec<ReactionSum> {
    let mut sums: Vec<ReactionSum> = Vec::new();
    for reaction in reactions {
        let mine = social_account_key(&reaction.author.to_string()) == me;
        match sums.iter_mut().find(|s| s.key == reaction.key) {
            Some(sum) => {
                sum.count += 1;
                sum.mine |= mine;
            }
            None => sums.push(ReactionSum {
                key: reaction.key.clone(),
                count: 1,
                mine,
            }),
        }
    }
    sums
}

#[cfg(test)]
#[path = "message_tests.rs"]
mod tests;
