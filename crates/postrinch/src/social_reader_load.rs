//! Loading the open post, on the loader's thread (loader.rs): the message
//! and its replies as its thread holds them, its body rendered for the
//! reader (`render_social_post`), and its place. A draft is shown by the
//! same steps for Preview ([`preview_of`]).

use postrinch_commands::{CommandResult, Commands, SocialItem};
use postrinch_store::SocialDraft;

use crate::notice_board::Attempt;
use crate::social_media::Media;
use crate::social_post::{ShownPost, media_by_id};
use crate::social_post_draft::{as_sent, draft_item};
use crate::social_reader::LoadedPost;
use crate::social_stream::MessageAt;
use crate::social_stream_load::{place_label, shown_replies};
use crate::state::State;

/// Load the post `at` into the reader, or say why it can't as what
/// `loading` came to. One gone meanwhile (deleted and dropped, or its
/// place left) closes, if it is still the one open.
pub fn answer(commands: &Commands, state: State, at: MessageAt, loading: Attempt) {
    let reader = state.social.reader;
    match loading.ended(load(commands, &at)) {
        Some(Some(loaded)) => reader.loaded.send(Some(loaded)),
        Some(None) => {
            // What was loaded for it goes, and it closes if still open:
            // another opened meanwhile, and what was loaded for that, stay.
            let of_it = at.clone();
            reader.loaded.update_send(move |loaded| {
                if loaded.as_ref().is_some_and(|l| l.at == of_it) {
                    *loaded = None;
                }
            });
            reader.open.update_send(move |open| {
                if open.as_ref() == Some(&at) {
                    *open = None;
                }
            });
        }
        None => {}
    }
}

/// The post `at` as loaded; `None` when it is gone, or its place is.
pub fn load(commands: &Commands, at: &MessageAt) -> CommandResult<Option<LoadedPost>> {
    // Its place left, or its account removed: it is gone, not unreadable.
    if !commands.knows_social_place(&at.account, &at.place)? {
        return Ok(None);
    }
    let Some(thread) = commands.social_thread(&at.account, &at.place, &at.id)? else {
        return Ok(None);
    };
    let replies = shown_replies(commands, &thread.root, thread.replies)?;
    let post = shown_post(commands, &thread.root, place_label(&thread.place))?;
    Ok(Some(LoadedPost {
        at: at.clone(),
        place: thread.place,
        root: thread.root,
        post,
        replies,
    }))
}

/// `item`, an article or memo in the place called `place`, as the reader
/// shows it; `None` for one deleted, or not a post.
pub fn shown_post(
    commands: &Commands,
    item: &SocialItem,
    place: String,
) -> CommandResult<Option<ShownPost>> {
    let (item, drafts) = as_sent(item);
    shown_as(commands, &item, &drafts, place)
}

/// `draft`, being written for the place called `place`, as readers will
/// see it once it is published: Preview.
pub fn preview_of(
    commands: &Commands,
    draft: &SocialDraft,
    place: String,
) -> CommandResult<Option<ShownPost>> {
    let (item, drafts) = draft_item(draft);
    shown_as(commands, &item, &drafts, place)
}

/// `item` shown, its files still here among `drafts`.
fn shown_as(
    commands: &Commands,
    item: &SocialItem,
    drafts: &[(String, Media)],
    place: String,
) -> CommandResult<Option<ShownPost>> {
    if item.message.deleted {
        return Ok(None);
    }
    let rendered = commands.render_social_post(&item.message)?;
    let media = media_by_id(item, drafts);
    Ok(ShownPost::of(item, rendered, place, &media))
}

#[cfg(test)]
#[path = "social_reader_load_tests.rs"]
mod tests;
