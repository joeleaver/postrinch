//! The post reader's state (docs/ofscp.md "Reading", the Social mockup's
//! "Articles, list and reader"): which article or memo is open, and what
//! was loaded for it, its replies with it. The loader fills it
//! (social_reader_load.rs); the reader is ui/social_reader.rs.
//!
//! **Opening a post.** Whatever lists posts (a stream's row, a view read as
//! a list, Home) opens one with [`State::open_social_post`], giving its
//! [`MessageAt`], and does nothing else: the reader loads it, marks it read
//! as it is shown, and is shown in the right pane of Social's main area
//! (ui/social.rs), where a thread opens beside a stream; opening one closes
//! the other. ✕ is [`State::close_social_post`]; opening another view or
//! tab closes it too, as it does a thread (social_actions.rs).

use postrinch_commands::{SocialItem, SocialPlaceInfo};
use rinch::prelude::*;
use rinch::{Effect, untracked};

use crate::loader::Request;
use crate::notice_object::Object;
use crate::social_post::ShownPost;
use crate::social_stream::{MessageAt, mark_read};
use crate::social_stream_shown::{Shown, to_mark};
use crate::state::{State, View};

/// The reader's signals. `Copy`, like the window's state.
#[derive(Clone, Copy)]
pub struct ReaderUi {
    /// The post open.
    pub open: Signal<Option<MessageAt>>,
    /// What was last loaded for it.
    pub loaded: Signal<Option<LoadedPost>>,
}

/// A post as loaded, with its place and its replies, oldest first.
#[derive(Debug, Clone, PartialEq)]
pub struct LoadedPost {
    pub at: MessageAt,
    pub place: SocialPlaceInfo,
    /// The message itself, to react to and mark read.
    pub root: SocialItem,
    /// The post as the reader shows it; `None` once it is deleted.
    pub post: Option<ShownPost>,
    pub replies: Vec<Shown>,
}

impl ReaderUi {
    pub fn new() -> Self {
        Self {
            open: Signal::new(None),
            loaded: Signal::new(None),
        }
    }

    /// The post loaded for what is open; `None` until it is, and for one
    /// gone meanwhile.
    pub fn shown(self) -> Option<LoadedPost> {
        let open = self.open.get()?;
        self.loaded.get().filter(|l| l.at == open)
    }
}

impl Default for ReaderUi {
    fn default() -> Self {
        Self::new()
    }
}

impl State {
    /// Open the post `at` in the reader, in place of a thread or a panel.
    pub fn open_social_post(self, at: MessageAt) {
        self.close_social_panel();
        batch(|| {
            self.social.stream.menu.set(None);
            self.social.stream.thread.set(None);
            self.social.reader.open.set(Some(at));
        });
    }

    /// ✕ on the reader.
    pub fn close_social_post(self) {
        self.social.reader.open.set(None);
    }

    /// Keep the open post loaded while Social shows it: again when sync or
    /// a change made here changes the store. Showing it marks it and its
    /// replies read, as a thread's are.
    pub fn load_social_post(self, ask: impl Fn(Request) + 'static) {
        let reader = self.social.reader;
        Effect::new(move || {
            self.revision.get();
            self.social.changed.get();
            if self.view.get() != View::Social {
                return;
            }
            let Some(at) = reader.open.get() else {
                return;
            };
            untracked(|| {
                let of = Object::place(&at.account, &at.place).part(&at.id);
                let loading = self.error.start_unasked("load a post", of);
                ask(Request::SocialPost(at, loading));
            });
        });
        let hidden = Memo::new(move || self.social_panel_open());
        Effect::new(move || {
            if hidden.get() || self.view.get() != View::Social {
                return;
            }
            let Some(loaded) = reader.shown() else {
                return;
            };
            untracked(|| self.mark_post_read(&loaded));
        });
    }

    /// Mark read the post shown and its replies.
    fn mark_post_read(self, loaded: &LoadedPost) {
        let items = std::iter::once(&loaded.root).chain(loaded.replies.iter().map(|r| &r.item));
        let unread = self
            .social
            .stream
            .kept_unread
            .with(|kept| to_mark(items, kept));
        if unread.is_empty() {
            return;
        }
        let Some(commands) = crate::actions::commands() else {
            return;
        };
        let accounts = mark_read(&commands, self.error, unread);
        for account in &accounts {
            crate::social_engine::nudge_outbox(account);
        }
        if !accounts.is_empty() {
            self.social.changed.update(|n| *n += 1);
        }
    }
}

#[cfg(test)]
#[path = "social_reader_tests.rs"]
mod tests;
