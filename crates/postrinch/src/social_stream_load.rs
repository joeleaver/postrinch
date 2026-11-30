//! Loading the open view's stream and its thread, on the loader's thread
//! (loader.rs): the newest messages up to the stream's limit, each body
//! cleaned for showing (`render_social`), in "All" the place each is in,
//! the view's places, and the open thread's messages.

use postrinch_commands::{ALL_CHANNELS, CommandResult, Commands, SocialItem, SocialPlaceInfo};
use postrinch_store::social_account_key;

use crate::social_stream::{Loaded, LoadedThread, StreamAsk};
use crate::social_stream_shown::{Shown, edited, with_edited};
use crate::state::State;

/// Load what `ask` wants into the stream's signals, or say why it can't.
pub fn answer(commands: &Commands, state: State, ask: StreamAsk) {
    match load(commands, &ask) {
        Ok(loaded) => state.social.stream.loaded.send(Some(loaded)),
        Err(e) => state.error.send(Some(e.to_string())),
    }
}

fn load(commands: &Commands, ask: &StreamAsk) -> CommandResult<Loaded> {
    let (page, places) = match &ask.tab {
        // All channels holds no messages of its own: a channel opened from
        // it is read by itself.
        Some(tab) if ask.view == ALL_CHANNELS => (
            commands.social_place_page(&tab.account, &tab.id, None, ask.limit)?,
            vec![commands.social_place(&tab.account, &tab.id)?],
        ),
        _ => (
            commands.social_view_page(&ask.view, ask.tab.as_ref(), None, ask.limit)?,
            commands.social_view_places(&ask.view)?,
        ),
    };
    // In "All" of a view of several places, each message says where it is.
    let named = ask.tab.is_none() && places.len() > 1;
    let mut messages = page
        .items
        .into_iter()
        .map(|item| {
            let place = named.then(|| place_of(&places, &item)).flatten();
            shown(commands, item, place)
        })
        .collect::<CommandResult<Vec<_>>>()?;
    messages.reverse();
    let thread = match &ask.thread {
        Some(at) => match commands.social_thread(&at.account, &at.place, &at.id)? {
            Some(t) => Some(LoadedThread {
                at: at.clone(),
                root: shown(commands, t.root, None)?,
                replies: t
                    .replies
                    .into_iter()
                    .map(|r| shown(commands, r, None))
                    .collect::<CommandResult<_>>()?,
                place: t.place,
            }),
            // Gone meanwhile (deleted and dropped, or the place left).
            None => None,
        },
        None => None,
    };
    Ok(Loaded {
        view: ask.view.clone(),
        tab: ask.tab.clone(),
        messages,
        older: page.older.is_some(),
        places,
        thread,
    })
}

/// A message with its body cleaned for showing. Pictures from the web wait
/// for the person (§5.3); those already fetched show.
fn shown(commands: &Commands, item: SocialItem, place: Option<String>) -> CommandResult<Shown> {
    let html = if item.message.deleted {
        String::new()
    } else {
        let html = commands.render_social(&item.message, false)?.html;
        if edited(&item.message) {
            with_edited(html)
        } else {
            html
        }
    };
    Ok(Shown { item, html, place })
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

/// A place's name with its group's: "Rust Audio › # general".
pub fn place_label(info: &SocialPlaceInfo) -> String {
    let glyph = crate::social_shown::place_glyph(info);
    match &info.group_name {
        Some(group) => format!("{group} › {glyph} {}", info.name),
        None => format!("{glyph} {}", info.name),
    }
}
