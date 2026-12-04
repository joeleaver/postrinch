//! A view read as a list with a reader (docs/ofscp.md "Reading", the
//! Social mockup's "Articles, list and reader" and "Home"): its posts,
//! articles and memos, newest first, one row each, and the post chosen
//! open in the reader beside it (social_reader.rs).
//!
//! The list is loaded as a stream is, by the same loader and with the same
//! paging (social_stream.rs, social_stream_load.rs, `Loaded::list`), and
//! shows nothing a stream doesn't: what it lists is the stream's `loaded`,
//! which post is chosen is the reader's `open`. It marks nothing read
//! itself; the reader does, as it shows a post. Its rows are
//! social_list_row.rs's; the pane is ui/social_list.rs.

use postrinch_commands::{BuiltInView, SocialViewEntry};
use postrinch_store::{PlaceRef, ReadAs};
use rinch::batch;

use crate::social_stream::Loaded;
use crate::state::State;

/// How an open view shows its messages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reads {
    /// As a stream, chat and posts alike, with threads beside it.
    Stream,
    /// As a list of its posts, with the reader beside it.
    List,
}

/// How an open view shows its messages, `None` where it shows none: All
/// channels streams the channel opened from it, `tab` (social_join.rs),
/// and Messages the conversation it has open (social_messages.rs),
/// however either is read; Drafts lists drafts. Any other view reads as it
/// says, Home as a list unless it is saved otherwise.
pub fn reads(entry: &SocialViewEntry, tab: Option<&PlaceRef>) -> Option<Reads> {
    match entry.built_in {
        Some(BuiltInView::AllChannels | BuiltInView::Messages) => {
            tab.is_some().then_some(Reads::Stream)
        }
        Some(built_in) if !built_in.shows_messages() => None,
        _ => Some(match entry.view.read_as {
            ReadAs::Stream => Reads::Stream,
            ReadAs::List => Reads::List,
        }),
    }
}

impl State {
    /// Whether the open view shows a list of posts.
    pub fn social_lists(self) -> bool {
        self.social.open_entry().is_some_and(|entry| {
            let tab = self.social.open_tab();
            reads(&entry, tab.as_ref()) == Some(Reads::List)
        })
    }

    /// The list's posts as loaded, when they are of the open view and tab;
    /// `None` while another's, or a stream, still shows.
    pub fn shown_list(self) -> Option<Loaded> {
        let open = self.social.open.get();
        let tab = self.social.open_tab();
        self.social
            .stream
            .loaded
            .get()
            .filter(|l| l.list && l.view == open && l.tab == tab)
    }

    /// The list was laid out or scrolled, `away` from its top or not, and
    /// near its end or not: while the person reads down it, what they see
    /// stays, however many new posts come; near its end it shows more,
    /// as a stream near its top does (`State::go_back_social`).
    pub fn social_list_moved(self, away: bool, near_end: bool) {
        let stream = self.social.stream;
        let open = stream
            .loaded
            .with(|l| l.as_ref().is_some_and(|l| l.list && self.is_open_social(l)));
        if open && stream.reading_back.get() != away {
            stream.reading_back.set(away);
        }
        self.go_back_social(near_end);
    }

    /// "Try again" on a list that failed to load.
    pub fn load_social_list_again(self) {
        let stream = self.social.stream;
        batch(|| {
            stream.failed.set(false);
            stream.again.update(|n| *n += 1);
        });
    }
}

#[cfg(test)]
#[path = "social_list_tests.rs"]
mod tests;
