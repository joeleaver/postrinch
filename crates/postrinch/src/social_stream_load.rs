//! Loading the open view's stream and its thread, on the loader's thread
//! (loader.rs): the newest messages up to the stream's limit, or down to
//! where the person reads and, in "All" of a view shown whole, no further
//! back than every place goes (social_stream_older.rs), each body
//! cleaned for showing (`render_social`), in "All" the place each is in,
//! the view's places, and the open thread's messages. A list's load is the
//! same, of the view's posts alone (social_list.rs).

use postrinch_commands::{
    ALL_CHANNELS, CommandResult, Commands, SocialCursor, SocialItem, SocialListing,
    SocialMessageRef, SocialPage, SocialPlaceInfo, SocialThread,
};
use postrinch_model::name_for_window;
use postrinch_store::{PlaceRef, social_account_key};

use crate::notice_board::Attempt;
use crate::social_stream::{Keep, Loaded, LoadedThread, MessageAt, PAGE, StreamAsk};
use crate::social_stream_older::{Reach, floor, next};
use crate::social_stream_shown::{Shown, edited, with_edited};
use crate::social_ui::is_place;
use crate::state::State;

/// Load what `ask` wants into the stream's signals, or say why it can't as
/// what `loading` came to. A channel opened from All channels that its
/// account no longer knows (left, or removed from its group) is no error:
/// it shows nothing, and All channels' places, loaded again with the same
/// change, no longer have it, so the list shows again.
pub fn answer(commands: &Commands, state: State, ask: StreamAsk, loading: Attempt) {
    let reaches = |places: &[&SocialPlaceInfo]| {
        ask.reaches
            .as_ref()
            .map_or_else(Vec::new, |r| r.of(places, &ask.older.skip))
    };
    let stream = state.social.stream;
    match loading.ended(load(commands, &ask, reaches)) {
        Some(loaded) => {
            stream.failed.send(false);
            stream.loaded.send(loaded);
        }
        None => stream.failed.send(true),
    }
}

/// Load what `ask` wants, with `reaches` to say how far back places go;
/// `None` when it is of a channel opened from All channels that is gone.
fn load(
    commands: &Commands,
    ask: &StreamAsk,
    reaches: impl Fn(&[&SocialPlaceInfo]) -> Vec<Reach>,
) -> CommandResult<Option<Loaded>> {
    let (shows_whole, places) = match opened(ask) {
        Some(at) => match commands.find_social_place(&at.account, &at.id)? {
            Some(place) => (true, vec![place]),
            None => return Ok(None),
        },
        None => (
            commands.social_view(&ask.view)?.shows_places_whole(),
            commands.social_view_places(&ask.view)?,
        ),
    };
    // How far back the places go is read before their messages: a page
    // kept in between is shown from the floor it had, not with a gap. A
    // filtered view goes on at their providers too, a page each time the
    // person asks (social_stream_older.rs, `Older::further`).
    // A list of posts never shows its places whole: showing it marks
    // nothing read, and its provider is asked a page at a time, as a
    // filtered view's.
    let whole = shows_whole && !ask.list;
    let reaches = {
        let shown: Vec<&SocialPlaceInfo> = places
            .iter()
            .filter(|p| ask.tab.as_ref().is_none_or(|tab| is_place(p, tab)))
            .collect();
        reaches(&shown)
    };
    // Only a view shown whole keeps to the floor, so it never shows a gap.
    // A filtered view shows every match it holds: its matches are few,
    // and hiding one held because another place goes less far back would
    // lose it until the person looked further back there.
    let floor = floor(&reaches).filter(|_| whole && ask.tab.is_none() && places.len() > 1);
    let page = read(commands, ask, floor)?;
    // In "All" of a view of several places, each message says where it is.
    let named = ask.tab.is_none() && places.len() > 1;
    let mut messages = page
        .items
        .into_iter()
        .map(|item| {
            let place = named.then(|| place_of(&places, &item)).flatten();
            shown(commands, item, place, None)
        })
        .collect::<CommandResult<Vec<_>>>()?;
    messages.reverse();
    let thread = match &ask.thread {
        Some(at) => match commands.social_thread(&at.account, &at.place, &at.id)? {
            Some(t) => Some(loaded_thread(commands, at, t)?),
            // Gone meanwhile (deleted and dropped, or the place left).
            None => None,
        },
        None => None,
    };
    Ok(Some(Loaded {
        view: ask.view.clone(),
        tab: ask.tab.clone(),
        whole,
        messages,
        older: page.older.is_some(),
        ask: next(&reaches).cloned(),
        limit: ask.limit,
        at: ask.older.at,
        places,
        thread,
        list: ask.list,
        replies: ask.replies,
        kept: ask.keep.clone(),
    }))
}

/// An open thread as shown.
fn loaded_thread(
    commands: &Commands,
    at: &MessageAt,
    t: SocialThread,
) -> CommandResult<LoadedThread> {
    let replies = shown_replies(commands, &t.root, t.replies)?;
    Ok(LoadedThread {
        at: at.clone(),
        root: shown(commands, t.root, None, None)?,
        replies,
        place: t.place,
    })
}

/// The replies to `root`, as shown under it: each that answers another
/// says whose.
pub(crate) fn shown_replies(
    commands: &Commands,
    root: &SocialItem,
    replies: Vec<SocialItem>,
) -> CommandResult<Vec<Shown>> {
    let root_id = root.message.id.clone();
    let authors: Vec<(String, String)> = std::iter::once(root)
        .chain(&replies)
        .map(|i| (i.message.id.clone(), i.message.author.clone()))
        .collect();
    let answering = |item: &SocialItem| {
        let parent = item.message.parent.as_ref().filter(|p| **p != root_id)?;
        let (_, author) = authors.iter().find(|(id, _)| id == parent)?;
        Some(name_for_window(
            &crate::social_stream_shown::author_names(author).0,
        ))
    };
    replies
        .into_iter()
        .map(|r| {
            let to = answering(&r);
            shown(commands, r, None, to)
        })
        .collect()
}

/// The replies to go on listing by themselves.
fn listing(ask: &StreamAsk) -> SocialListing {
    SocialListing {
        apart: ask
            .apart
            .iter()
            .map(|at| SocialMessageRef {
                account: at.account.clone(),
                place: at.place.clone(),
                id: at.id.clone(),
            })
            .collect(),
        posts: ask.list,
        replies: ask.replies,
    }
}

/// The channel opened from All channels, which holds no messages of its
/// own: the channel is read by itself, and whole.
fn opened(ask: &StreamAsk) -> Option<&PlaceRef> {
    ask.tab.as_ref().filter(|_| ask.view == ALL_CHANNELS)
}

/// The messages to show: the newest `limit`, and more down to the one to
/// keep, but none below `floor` unless it is shown already.
fn read(commands: &Commands, ask: &StreamAsk, floor: Option<i64>) -> CommandResult<SocialPage> {
    let listing = listing(ask);
    let page_of = |before: Option<&SocialCursor>, limit: usize| match opened(ask) {
        Some(at) => commands.social_place_page_listed(&at.account, &at.id, before, limit, &listing),
        None => {
            let tab = ask.tab.as_ref();
            commands.social_view_page_listed(&ask.view, tab, before, limit, &listing)
        }
    };
    let mut page = page_of(None, ask.limit)?;
    // Down to the message to keep, a page at a time from where the last
    // left off.
    while let Some(older) = page.older.take() {
        if ask.keep.as_ref().is_none_or(|keep| reaches_to(&page, keep)) {
            page.older = Some(older);
            break;
        }
        let more = page_of(Some(&older), PAGE)?;
        page.items.extend(more.items);
        page.older = more.older;
    }
    if let Some(floor) = floor {
        let floor = ask.keep.as_ref().map_or(floor, |k| floor.min(k.created));
        let read = page.items.len();
        page.items.retain(|i| i.message.created >= floor);
        if page.items.len() < read {
            page.older = None;
        }
    }
    Ok(page)
}

/// Whether `page` goes back to the message to keep, or past it when it is
/// gone.
fn reaches_to(page: &SocialPage, keep: &Keep) -> bool {
    page.items
        .last()
        .is_none_or(|oldest| oldest.message.created < keep.created)
        || page.items.iter().any(|i| MessageAt::of(i) == keep.at)
}

/// A message with its body cleaned for showing. Its pictures and files
/// show below it (social_media.rs).
fn shown(
    commands: &Commands,
    item: SocialItem,
    place: Option<String>,
    answering: Option<String>,
) -> CommandResult<Shown> {
    let html = if item.message.deleted {
        String::new()
    } else {
        let html = commands.render_social_body(&item.message)?.html;
        if edited(&item.message) {
            with_edited(html)
        } else {
            html
        }
    };
    let media = crate::social_media::media_of(&item);
    Ok(Shown {
        item,
        html,
        place,
        media,
        answering,
    })
}

/// Where a message is, as "All" names it: "Group › # channel", or the
/// other person in a conversation.
pub fn place_of(places: &[SocialPlaceInfo], item: &SocialItem) -> Option<String> {
    let m = &item.message;
    let key = social_account_key(&m.account);
    let info = places
        .iter()
        .find(|p| p.place.id == m.place && social_account_key(&p.place.account) == key)?;
    Some(place_label(info))
}

/// A place's name with its group's: "Rust Audio › # general", each name
/// made safe to show.
pub fn place_label(info: &SocialPlaceInfo) -> String {
    let glyph = crate::social_shown::place_glyph(info);
    let name = name_for_window(&info.name);
    match &info.group_name {
        Some(group) => format!("{} › {glyph} {name}", name_for_window(group)),
        None => format!("{glyph} {name}"),
    }
}

#[cfg(test)]
#[path = "social_stream_load_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "social_stream_load_timing.rs"]
mod timing;
