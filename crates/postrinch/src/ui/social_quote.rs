//! The line over a message in a stream that shows replies at their own
//! time, after the reply-style mockup: "↩ Ada | Has anyone tried…", the
//! message it answers quoted, which a click goes to
//! (social_stream_jump.rs); or "↩ to a message further back" for one whose
//! parent isn't kept, which opens what is held of its thread.

use postrinch_commands::SocialItem;
use postrinch_model::name_for_window;
use rinch::prelude::*;

use crate::social_stream_shown::author_names;
use crate::state::State;

/// The line over `item`; `None` for a message that answers none.
pub fn quote_line(
    __scope: &mut RenderScope,
    state: State,
    item: SocialItem,
    private: bool,
) -> Option<NodeHandle> {
    if item.apart {
        return Some(rsx! {
            button { class: "smsg-above link", title: "Open the thread",
                onclick: move || state.open_social_thread(&item),
                "\u{21a9} to a message further back"
            }
        });
    }
    let quote = item.quote.clone()?;
    let m = &item.message;
    let name = quoted_name(state, &m.account, &quote.author, private);
    let text = if quote.deleted {
        "Deleted".to_owned()
    } else {
        name_for_window(&quote.text)
    };
    let title = if quote.listed {
        "Go to it"
    } else {
        "Open it in its thread"
    };
    Some(rsx! {
        button { class: "smsg-quote", title: title,
            onclick: move || state.follow_quote(&item),
            "\u{21a9}"
            b { {name} }
            span { class: "smsg-quote-text", {text} }
        }
    })
}

/// Who wrote a quoted message, as the stream names people: "You" for the
/// person's own and by name in a private conversation, else the handle.
pub(super) fn quoted_name(state: State, account: &str, author: &str, private: bool) -> String {
    let own =
        postrinch_store::social_account_key(author) == postrinch_store::social_account_key(account);
    match (own, private) {
        (true, _) => "You".to_owned(),
        (false, true) => state.person_name(account, author),
        (false, false) => name_for_window(&author_names(author).0),
    }
}

#[cfg(test)]
#[path = "social_quote_tests.rs"]
mod tests;
