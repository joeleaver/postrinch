//! A Social view as agents write and read it: its settings in plain words,
//! as Social's view panel offers them. Only the settings given change.

use postrinch_commands::{SocialViewEntry, SocialViewTally};
use postrinch_store::{
    ContentKind, GroupRef, PlaceRef, ReadAs, SocialCount, SocialReplies, SocialView,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::view_shape::word;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SocialViewShape {
    /// What the sidebar calls it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The channels and conversations it shows, each by `account` and
    /// `place` as list_social_places gives them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub places: Option<Vec<ViewPlace>>,
    /// The groups it shows all the channels of, those made later too, each
    /// by `account` and `group` as list_social_places gives them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub groups: Option<Vec<ViewGroup>>,
    /// The kinds of message it shows: `chat`, `memo`, `article`; empty for
    /// every kind.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kinds: Option<Vec<String>>,
    /// Only messages this search finds: words, `from:someone@provider`,
    /// `tag:something`. Empty for every message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub search: Option<String>,
    /// How it reads: `stream` (as chat) or `list` (a list with a reader,
    /// as mail).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_as: Option<String>,
    /// Where replies show when it reads as a stream: `threads` (under what
    /// each answers, as "N replies") or `stream` (each at its own time,
    /// quoting what it answers).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replies: Option<String>,
    /// What the sidebar counts beside it: `unread`, `mentions` or `none`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<String>,
}

/// A place in a view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ViewPlace {
    pub account: String,
    pub place: String,
}

/// A group in a view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ViewGroup {
    pub account: String,
    pub group: String,
}

const KINDS: &[(&str, ContentKind)] = &[
    ("chat", ContentKind::Chat),
    ("memo", ContentKind::Memo),
    ("article", ContentKind::Article),
];

impl SocialViewShape {
    /// Change `view` as this asks. Whether its places are known, and the
    /// agent's, is the command layer's to say.
    pub fn apply(&self, view: &mut SocialView) -> Result<(), String> {
        if let Some(name) = &self.name {
            view.name = name.trim().to_owned();
        }
        if let Some(places) = &self.places {
            view.places = places
                .iter()
                .map(|p| PlaceRef {
                    account: p.account.trim().to_owned(),
                    id: p.place.trim().to_owned(),
                })
                .collect();
        }
        if let Some(groups) = &self.groups {
            view.groups = groups
                .iter()
                .map(|g| GroupRef {
                    account: g.account.trim().to_owned(),
                    uri: g.group.trim().to_owned(),
                })
                .collect();
        }
        if let Some(kinds) = &self.kinds {
            view.filters.kinds = kinds
                .iter()
                .map(|k| word("a kind", k, KINDS))
                .collect::<Result<_, _>>()?;
        }
        if let Some(search) = &self.search {
            view.filters.search = search.trim().to_owned();
        }
        if let Some(read_as) = &self.read_as {
            view.read_as = word(
                "read_as",
                read_as,
                &[("stream", ReadAs::Stream), ("list", ReadAs::List)],
            )?;
        }
        if let Some(replies) = &self.replies {
            view.replies = word(
                "replies",
                replies,
                &[
                    ("threads", SocialReplies::Threads),
                    ("stream", SocialReplies::Stream),
                ],
            )?;
        }
        if let Some(count) = &self.count {
            view.count = word(
                "count",
                count,
                &[
                    ("unread", SocialCount::Unread),
                    ("mentions", SocialCount::Mentions),
                    ("none", SocialCount::None),
                ],
            )?;
        }
        Ok(())
    }
}

/// A view as list_social_views shows it: its settings in the words
/// save_social_view takes, what it is, and its counts.
pub(crate) fn read(entry: &SocialViewEntry, tally: &SocialViewTally) -> Value {
    let v = &entry.view;
    let kind_word = |k: &ContentKind| KINDS.iter().find(|(_, c)| c == k).map(|(w, _)| *w);
    json!({
        "view": v.id,
        "name": v.name,
        "built_in": entry.built_in,
        "places": v.places.iter().map(|p| json!({ "account": p.account, "place": p.id })).collect::<Vec<_>>(),
        "groups": v.groups.iter().map(|g| json!({ "account": g.account, "group": g.uri })).collect::<Vec<_>>(),
        "kinds": v.filters.kinds.iter().filter_map(kind_word).collect::<Vec<_>>(),
        "search": v.filters.search,
        "read_as": v.read_as,
        "replies": v.replies,
        "count": v.count,
        "unread": tally.unread,
        "mentions": tally.mentions,
    })
}

/// A view not made yet, as the view panel starts one.
pub(crate) fn new_view() -> SocialView {
    SocialView {
        id: String::new(),
        order: 0,
        name: String::new(),
        places: Vec::new(),
        groups: Vec::new(),
        filters: Default::default(),
        read_as: Default::default(),
        count: Default::default(),
        replies: Default::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_settings_given_change() {
        let mut view = new_view();
        view.name = "Before".into();
        let shape: SocialViewShape = serde_json::from_value(json!({
            "places": [{ "account": "ada@groups.example", "place": "dm_bob" }],
            "kinds": ["Article", " memo "],
            "count": "mentions",
        }))
        .unwrap();
        shape.apply(&mut view).unwrap();
        assert_eq!(view.name, "Before");
        assert_eq!(view.places[0].id, "dm_bob");
        assert_eq!(
            view.filters.kinds,
            [ContentKind::Article, ContentKind::Memo]
        );
        assert_eq!(view.count, SocialCount::Mentions);
        assert_eq!(view.read_as, ReadAs::Stream);
        assert_eq!(view.replies, SocialReplies::Threads);
    }

    #[test]
    fn replies_show_in_threads_or_in_the_stream() {
        let mut view = new_view();
        let shape = |replies: &str| -> SocialViewShape {
            serde_json::from_value(json!({ "replies": replies })).unwrap()
        };
        shape(" Stream").apply(&mut view).unwrap();
        assert_eq!(view.replies, SocialReplies::Stream);
        shape("threads").apply(&mut view).unwrap();
        assert_eq!(view.replies, SocialReplies::Threads);
        assert!(shape("inline").apply(&mut view).is_err());
        let entry = postrinch_commands::SocialViewEntry {
            view,
            built_in: None,
            original: None,
        };
        let tally = postrinch_commands::SocialViewTally {
            id: entry.view.id.clone(),
            unread: 0,
            mentions: 0,
            called: 0,
        };
        let read = read(&entry, &tally);
        assert_eq!(read["replies"], "threads");
    }

    #[test]
    fn a_word_it_does_not_know_is_refused_with_those_it_does() {
        let shape = SocialViewShape {
            read_as: Some("grid".into()),
            ..Default::default()
        };
        let error = shape.apply(&mut new_view()).unwrap_err();
        assert!(error.contains("stream, list"), "{error}");
    }
}
