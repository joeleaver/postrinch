//! New social messages to tell the person of, as desktop notices tell new
//! mail (`crate::arrived`): the unread ones made since a moment that get
//! through their places' notices ([`super::notices`]), each with what a
//! notice says and where a click on it opens.

use std::collections::HashSet;

use postrinch_store::{
    PlaceKind, PlaceRef, SocialMessage, SocialPlace, SocialUnreadFacts, social_account_key,
};
use serde::{Deserialize, Serialize};

use super::notices::{Heard, Hearer, Hearing, Notice};
use super::places::place_name;
use super::str_at;
use super::told_calls::{self, Begun, CallStarted};
use super::views_built_in::{ALL_CHANNELS, HOME, MENTIONS, MESSAGES};
use crate::{CommandResult, Commands};

/// How long a notice's snippet runs, in characters, before it is cut.
const SNIPPET: usize = 140;

/// A new message to tell the person of.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SocialArrived {
    pub place: PlaceRef,
    /// A channel's name, or the other person in a conversation.
    pub place_name: String,
    /// A channel's group's name.
    pub group_name: Option<String>,
    pub conversation: bool,
    /// The message's id in its place.
    pub message: String,
    /// Its author's actor.
    pub author: String,
    pub created: i64,
    /// An article's or a memo's title.
    pub title: Option<String>,
    /// How its body starts, as plain text.
    pub snippet: String,
    /// Whether it is to the person: a private message, a mention or a
    /// reply to them.
    pub called: bool,
    /// The view a click opens: the first of the person's own views that
    /// shows the place, else Messages for a conversation, Mentions for a
    /// mention, Home for a followed channel, All channels otherwise.
    pub view: String,
}

/// What Social has to tell, from one pass over every place.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SocialNotices {
    /// How many unread messages get through their places' notices: the
    /// rail's badge for Social.
    pub noticed: usize,
    /// Those made at or after the moment asked about, newest first.
    pub arrived: Vec<SocialArrived>,
    /// Calls going that someone else began, at or after that moment, in
    /// channels heard for everything: each once, newest first.
    pub calls: Vec<CallStarted>,
}

impl Commands {
    /// What Social has to tell, in every account this caller sees: how
    /// many unread messages get through their places' notices, and those
    /// of them made at or after `since` (milliseconds since the epoch),
    /// newest first, at most `limit`. Arrival is judged by when a message
    /// was made, not when it reached this computer: catching up after a
    /// day away tells nothing of the day, as Mail does not.
    pub fn social_notices(&self, since: i64, limit: usize) -> CommandResult<SocialNotices> {
        let mut noticed = 0;
        // Each place heard, and what is to be told of its unread messages:
        // only the newest `limit` of those are read.
        let mut hearings: Vec<Hearing> = Vec::new();
        let mut found: Vec<(usize, SocialUnreadFacts, Notice)> = Vec::new();
        let mut hearer = Hearer::new(self);
        let mine = self.store.social_account_keys()?;
        // A channel's message heard through several accounts is told of
        // once (`super::twins`).
        let mut told = HashSet::new();
        // Each call once, whichever account hears its channel.
        let mut begun: Vec<(usize, Begun)> = Vec::new();
        let mut calls_told = HashSet::new();
        for account in self.store.social_accounts()? {
            if !self.sees_social(&account.actor) {
                continue;
            }
            for place in self.store.social_places(&account.actor)? {
                let hearing = hearer.hear(place)?;
                if hearing.heard == Heard::Nothing {
                    continue;
                }
                if let Some(call) = told_calls::begun(&hearing, since, &mine)
                    && calls_told.insert((hearing.place.id.clone(), call.call.clone()))
                {
                    begun.push((hearings.len(), call));
                }
                let (account, place) = (&hearing.place.account, &hearing.place.id);
                for unread in self.store.social_unread_facts(account, place)? {
                    let notice = self.notice_of(&hearing, &unread, &mine)?;
                    if !notice.told() {
                        continue;
                    }
                    if hearing.place.kind == PlaceKind::Channel
                        && !told.insert((place.clone(), unread.id.clone()))
                    {
                        continue;
                    }
                    noticed += 1;
                    if limit > 0 && unread.created >= since {
                        found.push((hearings.len(), unread, notice));
                    }
                }
                hearings.push(hearing);
            }
        }
        // Newest first, as `super::pages::order` sorts messages.
        let order = |(heard, unread, _): &(usize, SocialUnreadFacts, Notice)| {
            let place = &hearings[*heard].place;
            let (account, id) = (place.account.as_str(), place.id.as_str());
            (unread.created, account, id, unread.seq, unread.id.clone())
        };
        found.sort_by_cached_key(|f| std::cmp::Reverse(order(f)));
        let mut arrived = Vec::new();
        let mut views = None;
        for (heard, unread, notice) in found {
            if arrived.len() == limit {
                break;
            }
            let hearing = &hearings[heard];
            let (account, place) = (&hearing.place.account, &hearing.place.id);
            // One gone since it was counted is passed over.
            let Some(message) = self.store.social_message(account, place, &unread.id)? else {
                continue;
            };
            let views = match &mut views {
                Some(views) => views,
                None => views.insert(self.own_view_places()?),
            };
            arrived.push(self.told_of(hearing, message, notice, views)?);
        }
        begun.sort_by_key(|(_, call)| std::cmp::Reverse(call.at));
        let mut calls = Vec::new();
        for (heard, call) in begun {
            let views = match &mut views {
                Some(views) => views,
                None => views.insert(self.own_view_places()?),
            };
            calls.push(self.call_started(&hearings[heard], call, views)?);
        }
        Ok(SocialNotices {
            noticed,
            arrived,
            calls,
        })
    }

    /// What a notice says of `message`, and where it opens.
    fn told_of(
        &self,
        hearing: &Hearing,
        message: SocialMessage,
        notice: Notice,
        views: &[(String, Vec<PlaceRef>)],
    ) -> CommandResult<SocialArrived> {
        let place = &hearing.place;
        let r = PlaceRef {
            account: place.account.clone(),
            id: place.id.clone(),
        };
        let group_name = self.group_name(place)?;
        let conversation = place.kind == PlaceKind::Conversation;
        let view = view_opened(place, &r, message.mentions_me, views);
        let snippet = self.snippet(&message)?;
        Ok(SocialArrived {
            place_name: place_name(place),
            group_name,
            conversation,
            title: str_at(&message.message, "title").map(str::to_owned),
            author: message.author.clone(),
            created: message.created,
            called: notice == Notice::Called,
            message: message.id,
            snippet,
            view,
            place: r,
        })
    }

    /// The name of `place`'s group, when it is in one: its own name, else
    /// its URI.
    pub(super) fn group_name(&self, place: &SocialPlace) -> CommandResult<Option<String>> {
        Ok(match &place.group {
            Some(uri) => self
                .store
                .social_group(&place.account, uri)?
                .map(|g| str_at(&g.group, "name").unwrap_or(uri).to_owned()),
            None => None,
        })
    }

    /// The person's own views, each with the places it shows (accounts
    /// spelled as the store keys them), in the sidebar's order.
    pub(super) fn own_view_places(&self) -> CommandResult<Vec<(String, Vec<PlaceRef>)>> {
        let mut out = Vec::new();
        for entry in self.social_views()? {
            if entry.built_in.is_some() {
                continue;
            }
            // Every copy of a channel: a notice of any of them opens the
            // view, which shows one.
            let places = self
                .view_places_selected(&entry)?
                .into_iter()
                .map(|p| PlaceRef {
                    account: social_account_key(&p.account),
                    id: p.id,
                })
                .collect();
            out.push((entry.view.id, places));
        }
        Ok(out)
    }

    /// How `message`'s body starts, as plain text on one line, cut at
    /// [`SNIPPET`] characters.
    pub(crate) fn snippet(&self, message: &SocialMessage) -> CommandResult<String> {
        let rendered = self.render_social(message, false)?;
        let text = rinch_html::text(&rendered.html).visible;
        Ok(cut(&text.split_whitespace().collect::<Vec<_>>().join(" ")))
    }
}

/// The view a notice of `place` (`r`, as the store keys it) opens: the
/// first of the person's own `views` that shows it, else Messages for a
/// conversation, Mentions for what mentions the person, Home for a
/// followed channel, All channels otherwise.
pub(super) fn view_opened(
    place: &SocialPlace,
    r: &PlaceRef,
    mentions_me: bool,
    views: &[(String, Vec<PlaceRef>)],
) -> String {
    let own = views
        .iter()
        .find(|(_, places)| places.contains(r))
        .map(|(id, _)| id.clone());
    own.unwrap_or_else(|| {
        if place.kind == PlaceKind::Conversation {
            MESSAGES
        } else if mentions_me {
            MENTIONS
        } else if place.followed {
            HOME
        } else {
            ALL_CHANNELS
        }
        .to_owned()
    })
}

/// `text` cut at [`SNIPPET`] characters, with an ellipsis when cut.
fn cut(text: &str) -> String {
    match text.char_indices().nth(SNIPPET) {
        Some((at, _)) => format!("{}\u{2026}", text[..at].trim_end()),
        None => text.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::cut;

    #[test]
    fn a_snippet_is_cut_with_an_ellipsis_only_when_long() {
        assert_eq!(cut("short"), "short");
        let long = "word ".repeat(40);
        let snippet = cut(&long);
        assert!(snippet.ends_with('\u{2026}'));
        assert!(snippet.chars().count() <= 141);
    }
}
