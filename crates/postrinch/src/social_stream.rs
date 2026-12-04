//! The open view's stream and the thread beside it (docs/ofscp.md
//! "Reading", the Social mockup's stream and thread): what is loaded for
//! them, how far back the stream goes, which thread is open, and showing
//! them whole marking their messages read. The loader fills it
//! (social_stream_load.rs); what the person does to the messages is
//! social_write.rs's.

use std::collections::{HashMap, HashSet};

use postrinch_commands::{Commands, SocialItem, SocialPlaceInfo};
use postrinch_social::DraftFileUpload;
use postrinch_store::{PlaceRef, SocialReplies};
use rinch::prelude::*;
use rinch::{Effect, untracked};

use crate::loader::Request;
use crate::notice_board::{Attempt, NoticeBoard};
use crate::notice_object::{Object, Thing};
use crate::social_compose::Composer;
use crate::social_engine;
use crate::social_list::{Reads, reads};
use crate::social_stream_jump::Jump;
use crate::social_stream_older::{Older, Stamp, Wants};
use crate::social_stream_reach::Reaches;
use crate::social_stream_shown::{Shown, to_mark};
use crate::social_thread_start::Seek;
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
    /// the person scrolls to the oldest, and what a page of older ones
    /// from a provider brings.
    pub limit: Signal<usize>,
    /// Where the asks for messages older than the store holds are.
    pub older: Signal<Older>,
    /// Whether the person scrolled back from the newest: what they see
    /// stays, however many new messages come.
    pub reading_back: Signal<bool>,
    /// The thread open beside the stream.
    pub thread: Signal<Option<MessageAt>>,
    /// The place each composer posts to where its tab leaves a choice (in
    /// "All"), once the person has posted or chosen one there with ▾; by
    /// what it writes for.
    pub posting_to: Signal<HashMap<String, PlaceRef>>,
    /// The message's menu that is open.
    pub menu: Signal<Option<OpenMenu>>,
    /// Messages the person marked unread: showing them doesn't mark their
    /// places read again until a view or tab is opened.
    pub kept_unread: Signal<Vec<MessageAt>>,
    /// Replies the stream has shown by themselves (their thread begins
    /// further back): they stay where they are, once what they answer
    /// comes, until a view or tab is opened.
    pub apart: Signal<Vec<MessageAt>>,
    /// Looking further back for where the open thread begins.
    pub seek: Signal<Option<Seek>>,
    /// The composers' files on their way up.
    pub uploads: Signal<Vec<DraftFileUpload>>,
    /// The stream's composer and the thread's: they outlive a look at
    /// Mail, with what was being written.
    pub composer: Composer,
    pub thread_composer: Composer,
    /// A message the person asked to delete, until they confirm.
    pub deleting: Signal<Option<SocialItem>>,
    /// The last load of the stream failed: what shows may be of what was
    /// open before, and nothing else may load it again.
    pub failed: Signal<bool>,
    /// Asks the stream to load again, each time it changes.
    pub again: Signal<u64>,
    /// The quote followed, in a stream that shows replies at their own
    /// time, until Back (social_stream_jump.rs).
    pub jump: Signal<Option<Jump>>,
}

/// A message's open menu: its message may be drawn again meanwhile.
#[derive(Debug, Clone, PartialEq)]
pub struct OpenMenu {
    /// The message, in the pane the menu was opened in.
    pub of: String,
    /// ☺'s, rather than ⋯'s.
    pub react: bool,
    /// Whether it opened above its toolbar.
    pub above: bool,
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
#[derive(Debug, Clone)]
pub struct StreamAsk {
    pub view: String,
    /// The tab chosen; `None` for All.
    pub tab: Option<PlaceRef>,
    pub limit: usize,
    pub thread: Option<MessageAt>,
    /// Replies to go on showing by themselves ([`StreamUi::apart`]).
    pub apart: Vec<MessageAt>,
    /// A message to show, with all newer ones, whatever the limit: the
    /// oldest shown while the person reads back, or a followed quote's
    /// ([`StreamUi::keep`]).
    pub keep: Option<Keep>,
    pub older: Wants,
    /// What says how far back places go; `None` where the engine doesn't
    /// run (the demo).
    pub reaches: Option<Reaches>,
    /// Whether it is for a list (social_list.rs): the view's posts alone,
    /// and no thread.
    pub list: bool,
    /// Where the view's replies show; a list's are in their threads.
    pub replies: SocialReplies,
}

/// A message and when it was made.
#[derive(Debug, Clone, PartialEq)]
pub struct Keep {
    pub at: MessageAt,
    pub created: i64,
}

/// A stream as loaded.
#[derive(Debug, Clone, PartialEq)]
pub struct Loaded {
    /// The view and tab it is of.
    pub view: String,
    pub tab: Option<PlaceRef>,
    /// Whether it shows its places' messages all, so that showing them
    /// marks the places read.
    pub whole: bool,
    /// Its messages, oldest first.
    pub messages: Vec<Shown>,
    /// Whether older messages that may be shown wait in the store.
    pub older: bool,
    /// The place whose provider to ask once none do; `None` at the
    /// beginning, and where providers aren't asked.
    pub ask: Option<PlaceRef>,
    /// The limit it was loaded to.
    pub limit: usize,
    /// Where the asks were when it was loaded.
    pub at: Stamp,
    /// The view's places: where its composer may post, and whether each
    /// takes reactions.
    pub places: Vec<SocialPlaceInfo>,
    /// The open thread, when one is.
    pub thread: Option<LoadedThread>,
    /// Whether it is a list's (social_list.rs): the view's posts alone,
    /// which showing doesn't mark read.
    pub list: bool,
    /// Where its replies show: in their threads, or each in the stream at
    /// its own time, quoting what it answers.
    pub replies: SocialReplies,
    /// The message it was loaded back to, with every newer one
    /// ([`StreamAsk::keep`]).
    pub kept: Option<Keep>,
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
            older: Signal::new(Older::default()),
            reading_back: Signal::new(false),
            thread: Signal::new(None),
            posting_to: Signal::new(HashMap::new()),
            menu: Signal::new(None),
            kept_unread: Signal::new(Vec::new()),
            apart: Signal::new(Vec::new()),
            seek: Signal::new(None),
            uploads,
            composer: Composer::new(uploads),
            thread_composer: Composer::new(uploads),
            deleting: Signal::new(None),
            failed: Signal::new(false),
            again: Signal::new(0),
            jump: Signal::new(None),
        }
    }

    /// Start again from the newest page, with no thread open: a view or
    /// tab is opened, be it the one shown already.
    pub fn reset(self) {
        self.limit.set(PAGE);
        self.older.update(Older::reset);
        self.reading_back.set(false);
        self.thread.set(None);
        self.menu.set(None);
        self.kept_unread.set(Vec::new());
        self.apart.set(Vec::new());
        self.seek.set(None);
        self.failed.set(false);
        self.jump.set(None);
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
    /// A view read as a list loads its posts the same way (social_list.rs).
    /// One listing drafts has no stream; nor has All channels until one of
    /// its channels is opened, or Messages until a conversation is.
    pub fn load_social_stream(self, ask: impl Fn(Request) + 'static) {
        let shown = Memo::new(move || self.view.get() == View::Social);
        let older = Memo::new(move || self.social.stream.older.with(Older::wants));
        Effect::new(move || {
            self.revision.get();
            self.social.changed.get();
            self.social.stream.again.get();
            if !shown.get() {
                return;
            }
            let Some(entry) = self.social.open_entry() else {
                return;
            };
            let tab = self.social.open_tab();
            let Some(reads) = reads(&entry, tab.as_ref()) else {
                self.social.stream.loaded.set(None);
                return;
            };
            let list = reads == Reads::List;
            let replies = if list {
                SocialReplies::Threads
            } else {
                entry.view.replies
            };
            let thread = self.social.stream.thread.get();
            let ask_for = StreamAsk {
                view: entry.view.id,
                tab,
                limit: self.social.stream.limit.get(),
                thread: thread.filter(|_| !list),
                apart: untracked(|| self.social.stream.apart.get()),
                keep: untracked(|| self.social.stream.keep()),
                older: older.get(),
                reaches: crate::actions::sync().map(|sync| Reaches::new(sync.store)),
                list,
                replies,
            };
            untracked(|| {
                let loading = self.loading_stream(&ask_for);
                ask(Request::SocialStream(Box::new(ask_for), loading));
            });
        });
        // A Send that waited for files being read goes once they are in.
        for composer in [
            self.social.stream.composer,
            self.social.stream.thread_composer,
        ] {
            Effect::new(move || {
                let due = composer.due.get();
                if due.is_empty() {
                    return;
                }
                untracked(|| {
                    composer.due.set(Vec::new());
                    for message in due {
                        self.send_social_message(composer, message);
                    }
                });
            });
        }
        // Showing messages marks them read: the newest shown in each
        // place, whose marker moves there (§7.7). The counts follow. What a
        // panel hides is not shown until the panel closes.
        let hidden = Memo::new(move || (self.social_stream_hidden(), self.social_panel_open()));
        Effect::new(move || {
            hidden.get();
            let Some(loaded) = self.social.stream.loaded.get() else {
                return;
            };
            untracked(|| {
                self.hold_apart(&loaded);
                self.mark_shown_read(&loaded);
            });
        });
    }

    /// The stream on screen, when Social shows one, or the list of a view
    /// read so.
    pub fn shown_stream(self) -> Option<Thing> {
        if self.view.get() != View::Social {
            return None;
        }
        let entry = self.social.open_entry()?;
        let tab = self.social.open_tab();
        reads(&entry, tab.as_ref())?;
        Some(Thing::stream(&entry.view.id, tab.as_ref()))
    }

    /// The messages the stream and its thread show, as notices know them:
    /// what fails on one is told while it shows. A tombstone its provider
    /// has shows nothing to act on; `None` before anything is loaded.
    ///
    /// A post sent shows under its provider's id, so what failed on it
    /// while unsent goes then, on purpose: that id can't be acted on again.
    /// Anywhere else that shows messages with ☺ or ⋯ must add them here,
    /// or their errors stay.
    pub fn shown_messages(self) -> Option<HashSet<Thing>> {
        let live = |item: &SocialItem| !item.message.deleted || item.pending.is_some();
        // The post open, not one closed or of a view left.
        let post: Option<Vec<Thing>> = self.social.reader.shown().map(|loaded| {
            let replies = loaded.replies.iter().map(|r| &r.item);
            let shown = std::iter::once(&loaded.root).chain(replies);
            shown
                .filter(|i| live(i))
                .map(|i| Thing::social_message(&i.message))
                .collect()
        });
        let stream: Option<HashSet<Thing>> = self.social.stream.loaded.with(|loaded| {
            let loaded = loaded.as_ref()?;
            let thread = loaded.thread.iter();
            let thread = thread.flat_map(|t| std::iter::once(&t.root).chain(&t.replies));
            let shown = loaded.messages.iter().chain(thread);
            let live = shown.filter(|s| live(&s.item));
            Some(live.map(|s| Thing::social_message(s.message())).collect())
        });
        match (stream, post) {
            (None, None) => None,
            (stream, post) => Some(
                stream
                    .into_iter()
                    .flatten()
                    .chain(post.into_iter().flatten())
                    .collect(),
            ),
        }
    }

    /// A stream about to load, its thread with it, as with `opening`: what
    /// it came to is told only while that stream is on screen.
    fn loading_stream(self, ask: &StreamAsk) -> Attempt {
        let mut of = Object::new(ask.view.as_str());
        if let Some(tab) = &ask.tab {
            of = of.part(&tab.account).part(&tab.id);
        }
        let of = of.of(Thing::stream(&ask.view, ask.tab.as_ref()));
        self.error.start_unasked("load a stream", of)
    }

    /// Whether `loaded` is of what is open now. What was open before shows
    /// until that is loaded.
    pub fn is_open_social(self, loaded: &Loaded) -> bool {
        loaded.view == self.social.open.get()
            && loaded.tab == self.social.open_tab()
            && self.social.stream.older.with(|o| o.shows(loaded.at))
    }

    /// Keep showing by themselves the replies `loaded` shows so, if it is
    /// of what is open.
    fn hold_apart(self, loaded: &Loaded) {
        // A stream that lists every reply holds none apart.
        if !self.is_open_social(loaded) || loaded.replies == SocialReplies::Stream {
            return;
        }
        let shown = loaded.messages.iter().filter(|s| s.item.apart);
        let new: Vec<MessageAt> = self.social.stream.apart.with(|held| {
            shown
                .map(|s| MessageAt::of(&s.item))
                .filter(|at| !held.contains(at))
                .collect()
        });
        if !new.is_empty() {
            self.social.stream.apart.update(|held| held.extend(new));
        }
    }

    /// Mark read what `loaded` shows, if it is still what the window shows.
    fn mark_shown_read(self, loaded: &Loaded) {
        let shown = self.view.get() == View::Social
            && marks(
                loaded,
                &self.social.open.get(),
                self.social.open_tab().as_ref(),
            );
        // A call channel shows its call, not its messages.
        let calls =
            (self.social.shown_place()).is_some_and(|p| crate::social_call::is_call_channel(&p));
        if !shown || calls || self.social_stream_hidden() {
            return;
        }
        // A panel takes the thread's place, and another thread may have
        // been opened since.
        let open = self.social.stream.thread.get();
        let thread = (loaded.thread.iter())
            .filter(|t| !self.social_panel_open() && open.as_ref() == Some(&t.at));
        let items = loaded
            .messages
            .iter()
            .chain(thread.flat_map(|t| std::iter::once(&t.root).chain(t.replies.iter())))
            .map(|s| &s.item);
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
        // Their providers are told, as of any other change.
        for account in &accounts {
            social_engine::nudge_outbox(account);
        }
        if !accounts.is_empty() {
            self.social.changed.update(|n| *n += 1);
        }
    }
}

/// Whether showing `loaded` marks its messages read, with the view `open`
/// and the tab `tab` open: it is theirs, and shows its places whole. A
/// list never does: the reader marks the post it opens.
fn marks(loaded: &Loaded, open: &str, tab: Option<&PlaceRef>) -> bool {
    loaded.whole && !loaded.list && loaded.view == open && loaded.tab.as_ref() == tab
}

/// Mark each place read up to its message, until one can't be: `errors`
/// says why, until that place is marked. Returns the accounts something
/// was marked for.
pub(crate) fn mark_read(
    commands: &Commands,
    errors: NoticeBoard,
    unread: Vec<(String, String, String)>,
) -> Vec<String> {
    let mut accounts = Vec::new();
    for (account, place, id) in unread {
        let attempt = errors.start_unasked("mark a place read", Object::place(&account, &place));
        let marked = commands.mark_social_read(&account, &place, Some(&id));
        match attempt.ended(marked) {
            Some(0) => {}
            Some(_) if accounts.contains(&account) => {}
            Some(_) => accounts.push(account),
            None => break,
        }
    }
    accounts
}

#[cfg(test)]
#[path = "social_stream_tests.rs"]
mod tests;
