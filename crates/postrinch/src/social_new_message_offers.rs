//! Whom a new private conversation is offered to as one types in To, and
//! whom Start writes to (social_new_message.rs).

use postrinch_commands::SocialConversation;
use postrinch_social::Groupmate;

use crate::social_people::{People, name_of};
use crate::social_stream_shown::author_names;

/// How many people are offered at once.
pub const OFFERED: usize = 8;

/// Someone offered to write to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    pub user: String,
    pub name: String,
    /// A group shared with them, where no conversation is.
    pub group: Option<String>,
}

/// The address that was typed whole, if one was: it goes to them, whoever
/// else is offered.
pub fn whole(typed: &str) -> Option<String> {
    let typed = typed.trim();
    let typed = typed.strip_prefix('@').unwrap_or(typed);
    typed
        .split_once('@')
        .is_some_and(|(handle, domain)| !handle.is_empty() && !domain.is_empty())
        .then(|| typed.to_owned())
}

/// The people offered to write to as `from` for what was typed: those it
/// has conversations with, the latest first, then those it shares a group
/// with; at most [`OFFERED`], and among them the one `marked` while it
/// still matches.
pub fn offers(
    typed: &str,
    from: &str,
    conversations: &[SocialConversation],
    mates: &[Groupmate],
    people: &People,
    marked: Option<&str>,
) -> Vec<Offer> {
    let typed = typed.trim().to_lowercase();
    let typed = typed.strip_prefix('@').unwrap_or(&typed);
    let partners = conversations
        .iter()
        .filter(|c| c.place.place.account.eq_ignore_ascii_case(from))
        .map(|c| (c.place.name.as_str(), None, None));
    let mates = mates.iter().map(|m| {
        let group = m.group_name.as_deref();
        (m.user.as_str(), m.nickname.as_deref(), group)
    });
    let mut found: Vec<Offer> = Vec::new();
    for (user, nickname, group) in partners.chain(mates) {
        if user.eq_ignore_ascii_case(from) {
            continue;
        }
        if found.iter().any(|o| o.user.eq_ignore_ascii_case(user)) {
            continue;
        }
        let profile = name_of(people, from, user);
        let handle = author_names(user).0;
        let name = match nickname {
            Some(nickname) if profile == handle => nickname.to_owned(),
            _ => profile,
        };
        let matches = [name.as_str(), nickname.unwrap_or_default(), user]
            .iter()
            .any(|said| said.to_lowercase().contains(typed));
        if matches {
            found.push(Offer {
                user: user.to_owned(),
                name,
                group: group.map(str::to_owned),
            });
        }
    }
    cut(found, marked)
}

/// The first [`OFFERED`] of `found`, with the one marked kept in the last
/// place if it comes later: names and conversations that load meanwhile
/// do not take away whom Start writes to.
fn cut(mut found: Vec<Offer>, marked: Option<&str>) -> Vec<Offer> {
    if found.len() <= OFFERED {
        return found;
    }
    let late = marked.and_then(|m| found.iter().skip(OFFERED).position(|o| o.user == m));
    let kept = late.map(|at| found.swap_remove(OFFERED + at));
    found.truncate(OFFERED);
    if let Some(kept) = kept {
        found[OFFERED - 1] = kept;
    }
    found
}

/// Whom Start writes to: the address typed whole, or else the one marked
/// of those offered. An address typed whole gives way only to the arrow
/// keys. Nobody, where the one marked is offered no more: another is not
/// written to in their place.
pub fn chosen(typed: &str, marked: Option<&str>, offered: &[Offer]) -> Option<String> {
    if let Some(marked) = marked {
        let offer = offered.iter().find(|o| o.user == marked)?;
        return Some(offer.user.clone());
    }
    whole(typed).or_else(|| {
        let first = (!typed.trim().is_empty()).then(|| offered.first())??;
        Some(first.user.clone())
    })
}
