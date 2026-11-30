//! The open view's stream and the thread beside it (docs/ofscp.md
//! "Reading", the Social mockup's stream and thread): what is loaded for
//! them, how far back the stream goes, which thread is open, and showing
//! them marking their messages read. The loader fills it
//! (social_stream_load.rs); what the person does to the messages is
//! social_write.rs's.

use postrinch_commands::{BuiltInView, SocialItem, SocialPlaceInfo};
use postrinch_social::DraftFileUpload;
use postrinch_store::{PlaceRef, ReadAs};
use rinch::prelude::*;
use rinch::{Effect, untracked};

use crate::loader::Request;
use crate::social_compose::Composer;
use crate::social_stream_shown::{Shown, to_mark};
use crate::state::{State, View};

/// How many messages the stream shows at first, and how many more each
/// time it is scrolled to its top.
pub const PAGE: usize = 50;

/// The stream's signals. `Copy`, like the window's state.
#[derive(Clone, Copy)]
pub struct StreamUi {
    /// What was last loaded, and for which view and tab.
    pub loaded: Signal<Option<Loaded>>,
    /// How many messages to show, newest first: [`PAGE`] more each time
    /// the person scrolls to the oldest.
    pub limit: Signal<usize>,
    /// The thread open beside the stream.
    pub thread: Signal<Option<MessageAt>>,
    /// The place the view's composer posts to in "All", once the person
    /// has posted or chosen one with ▾.
    pub posting_to: Signal<Option<PlaceRef>>,
    /// The message whose ☺ (`true`) or ⋯ (`false`) menu is open.
    pub menu: Signal<Option<(String, bool)>>,
    /// Messages the person marked unread: showing them doesn't mark their
    /// places read again until another view or tab is opened.
    pub kept_unread: Signal<Vec<MessageAt>>,
    /// The composers' files on their way up.
    pub uploads: Signal<Vec<DraftFileUpload>>,
    /// The stream's composer and the thread's: they outlive a look at
    /// Mail, with what was being written.
    pub composer: Composer,
    pub thread_composer: Composer,
    /// A message the person asked to delete, until they confirm.
    pub deleting: Signal<Option<SocialItem>>,
}

/// A message, by its account, place and id.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct MessageAt {
    pub account: String,
    pub place: String,
    pub id: String,
}

impl MessageAt {
    pub fn of(item: &SocialItem) -> Self {
        let m = &item.message;
        Self {
            account: m.account.clone(),
            place: m.place.clone(),
            id: m.id.clone(),
        }
    }
}

/// What the stream asked the loader for.
#[derive(Debug, Clone, PartialEq)]
pub struct StreamAsk {
    pub view: String,
    /// The tab chosen; `None` for All.
    pub tab: Option<PlaceRef>,
    pub limit: usize,
    pub thread: Option<MessageAt>,
}

/// A stream as loaded.
#[derive(Debug, Clone, PartialEq)]
pub struct Loaded {
    /// The view and tab it is of.
    pub view: String,
    pub tab: Option<PlaceRef>,
    /// Its messages, oldest first.
    pub messages: Vec<Shown>,
    /// Whether older messages wait beyond these.
    pub older: bool,
    /// The view's places: where its composer may post, and whether each
    /// takes reactions.
    pub places: Vec<SocialPlaceInfo>,
    /// The open thread, when one is.
    pub thread: Option<LoadedThread>,
}

/// An open thread as loaded: its place, the message it answers and the
/// replies, oldest first.
#[derive(Debug, Clone, PartialEq)]
pub struct LoadedThread {
    pub at: MessageAt,
    pub place: SocialPlaceInfo,
    pub root: Shown,
    pub replies: Vec<Shown>,
}

impl StreamUi {
    pub fn new() -> Self {
        let uploads = Signal::new(Vec::new());
        Self {
            loaded: Signal::new(None),
            limit: Signal::new(PAGE),
            thread: Signal::new(None),
            posting_to: Signal::new(None),
            menu: Signal::new(None),
            kept_unread: Signal::new(Vec::new()),
            uploads,
            composer: Composer::new(uploads),
            thread_composer: Composer::new(uploads),
            deleting: Signal::new(None),
        }
    }

    /// Start again from the newest page, with no thread open: another view
    /// or tab is shown.
    pub fn reset(self) {
        self.limit.set(PAGE);
        self.thread.set(None);
        self.menu.set(None);
        self.kept_unread.set(Vec::new());
    }
}

impl Default for StreamUi {
    fn default() -> Self {
        Self::new()
    }
}

impl State {
    /// Keep the open view's stream loaded while Social shows one: again
    /// when sync or a change made here changes the store, another view or
    /// tab is chosen, the person scrolls back for more, or a thread opens.
    /// A view read as a list, or one listing drafts, has no stream; nor
    /// has All channels until one of its channels is opened.
    pub fn load_social_stream(self, ask: impl Fn(Request) + 'static) {
        let shown = Memo::new(move || self.view.get() == View::Social);
        Effect::new(move || {
            self.revision.get();
            self.social.changed.get();
            if !shown.get() {
                return;
            }
            let Some(entry) = self.social.open_entry() else {
                return;
            };
            let tab = self.social.open_tab();
            let streams = match entry.built_in {
                // A channel opened from it (social_join.rs).
                Some(BuiltInView::AllChannels) => tab.is_some(),
                Some(b) if !b.shows_messages() => false,
                _ => entry.view.read_as == ReadAs::Stream,
            };
            if !streams {
                self.social.stream.loaded.set(None);
                return;
            }
            let ask_for = StreamAsk {
                view: entry.view.id,
                tab,
                limit: self.social.stream.limit.get(),
                thread: self.social.stream.thread.get(),
            };
            untracked(|| ask(Request::SocialStream(Box::new(ask_for))));
        });
        // Showing messages marks them read: the newest shown in each
        // place, whose marker moves there (§7.7). The counts follow.
        Effect::new(move || {
            let Some(loaded) = self.social.stream.loaded.get() else {
                return;
            };
            untracked(|| self.mark_shown_read(&loaded));
        });
    }

    /// Mark read what `loaded` shows, if it is still what the window shows.
    fn mark_shown_read(self, loaded: &Loaded) {
        if self.view.get() != View::Social || self.social.open.get() != loaded.view {
            return;
        }
        let items = loaded
            .messages
            .iter()
            .chain(
                loaded
                    .thread
                    .iter()
                    .flat_map(|t| std::iter::once(&t.root).chain(t.replies.iter())),
            )
            .map(|s| &s.item);
        let marks = self
            .social
            .stream
            .kept_unread
            .with(|kept| to_mark(items, kept));
        if marks.is_empty() {
            return;
        }
        let Some(commands) = crate::actions::commands() else {
            return;
        };
        let mut marked = 0;
        for (account, place, id) in marks {
            match commands.mark_social_read(&account, &place, Some(&id)) {
                Ok(n) => marked += n,
                Err(e) => {
                    self.error.set(Some(e.to_string()));
                    return;
                }
            }
        }
        if marked > 0 {
            self.social.changed.update(|n| *n += 1);
        }
    }
}
