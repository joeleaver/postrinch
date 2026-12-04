//! A list's rows (social_list.rs), after the Social mockup's `postRow` and
//! `feedRow`: newest first, each post's head, its time as a list row says
//! it, its title, a line of what it says, and its cover small beside them.
//! A view's list heads each row with who wrote it and its kind; Home, which
//! gathers many places, with the group and channel it is in, and puts who
//! wrote it before the line. Pure (social_list_row_tests.rs).

use std::collections::HashSet;

use jiff::Zoned;
use postrinch_commands::SocialPlaceInfo;
use postrinch_model::{Timestamp, name_for_window};
use postrinch_store::social_account_key;

use crate::social_media::Media;
use crate::social_post::PostKind;
use crate::social_post_row::PostRow;
use crate::social_shown::GroupMark;
use crate::social_stream::{Loaded, MessageAt};
use crate::social_stream_shown::{Shown, author_names};

/// A post's row.
#[derive(Debug, Clone, PartialEq)]
pub struct ListRow {
    /// The post, as the reader opens it.
    pub at: MessageAt,
    /// Changes whenever what the row shows does, but not when it is read:
    /// whether it is, and whether it is chosen, the row asks as it goes.
    pub key: String,
    pub head: Head,
    /// "10:05" today, "Tue" this week, then the date.
    pub time: String,
    pub title: Option<String>,
    /// A line of what it says: on Home, after who wrote it.
    pub line: Option<String>,
    /// An article's cover.
    pub thumb: Option<Media>,
}

/// What a row's first line says before its time.
#[derive(Debug, Clone, PartialEq)]
pub enum Head {
    /// A view's list: who wrote it, their face's letter and colour by
    /// `actor`, and what kind of post it is.
    Author {
        actor: String,
        name: String,
        kind: PostKind,
    },
    /// Home: the group's square and name, then the channel's.
    Place {
        group: Option<GroupMark>,
        channel: String,
    },
}

/// The rows of the posts `loaded` holds, newest first: with each one's
/// group and channel on `home`, with who wrote it elsewhere. A post that
/// is deleted has none.
pub fn rows(loaded: &Loaded, home: bool, now: &Zoned) -> Vec<ListRow> {
    loaded
        .messages
        .iter()
        .rev()
        .filter_map(|shown| row(shown, &loaded.places, home, now))
        .collect()
}

/// The posts `loaded` holds that are unread.
pub fn unread(loaded: &Loaded) -> HashSet<MessageAt> {
    loaded
        .messages
        .iter()
        .filter(|s| s.message().unread)
        .map(|s| MessageAt::of(&s.item))
        .collect()
}

fn row(shown: &Shown, places: &[SocialPlaceInfo], home: bool, now: &Zoned) -> Option<ListRow> {
    let post = PostRow::of(shown)?;
    let m = shown.message();
    let author = name_for_window(&author_names(&m.author).0);
    let (head, line) = if home {
        let line = match post.line {
            Some(line) => format!("{author}: {line}"),
            None => author,
        };
        (place_head(places, shown), Some(line))
    } else {
        let head = Head::Author {
            actor: m.author.clone(),
            name: author,
            kind: post.kind,
        };
        (head, post.line)
    };
    let time = crate::dates::short(Timestamp::from_millis(m.created), now);
    let key = format!(
        "{}|{}",
        shown.key(),
        crate::social_stream_shown::hash(&format!("{head:?}|{line:?}"))
    );
    Some(ListRow {
        at: MessageAt::of(&shown.item),
        key,
        head,
        time,
        title: post.title,
        line,
        thumb: post.cover,
    })
}

/// Home's head for `shown`: the group and channel it is in, by the view's
/// places, each name made safe to show.
fn place_head(places: &[SocialPlaceInfo], shown: &Shown) -> Head {
    let m = shown.message();
    let key = social_account_key(&m.account);
    let info = places
        .iter()
        .find(|p| p.place.id == m.place && social_account_key(&p.place.account) == key);
    let Some(info) = info else {
        return Head::Place {
            group: None,
            channel: String::new(),
        };
    };
    let group = info
        .place
        .group
        .clone()
        .zip(info.group_name.clone())
        .map(|(uri, name)| GroupMark { uri, name });
    Head::Place {
        group,
        channel: name_for_window(&info.name),
    }
}

#[cfg(test)]
#[path = "social_list_row_tests.rs"]
mod tests;
