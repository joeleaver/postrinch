//! Loading what the window shows, on threads of their own, so the window
//! never waits for the store: the UI thread asks, the loader answers into
//! the window's signals. When asks pile up, only the newest of each kind
//! is answered. The open thread and its labels load on a thread apart from
//! lists and search, so a folder that takes seconds to list never holds up
//! what the person is reading.

use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};

use std::collections::HashMap;

use postrinch_commands::{Commands, Grouping};
use postrinch_model::{EmailAddress, ProviderThreadId, SavedView};

use crate::changes;
use crate::notice_board::Attempt;
use crate::state::{PeopleFind, State};

/// The least time between two hand-backs of freed memory (`serve`).
const RELEASE_EVERY: Duration = Duration::from_secs(30);
/// How many people a sender or recipient picker offers.
const PEOPLE_LIMIT: usize = 30;
/// How many threads a search shows.
const SEARCH_LIMIT: usize = 100;
/// Loads slower than this are logged, to find what to make faster.
const SLOW: Duration = Duration::from_millis(250);

/// Something the window wants loaded.
#[derive(Debug)]
pub enum Request {
    /// A page of the view's threads, then the sidebar and the views.
    Lists {
        /// The view as shown, in its own order.
        view: SavedView,
        shown: usize,
        /// Conversations, or one message at a time.
        grouping: Grouping,
        /// Loading the list, from when it was asked for: leaving the view
        /// before it loads tells nothing of it.
        loading: Attempt,
    },
    /// Settings' accounts.
    Accounts,
    /// A search's results, or none.
    Search {
        query: Option<(String, Attempt)>,
        /// The accounts it looks in (every account for none).
        accounts: Vec<EmailAddress>,
        grouping: Grouping,
    },
    /// The open thread, or none.
    Thread {
        thread: Option<(EmailAddress, ProviderThreadId, Attempt)>,
        /// Whose pictures from the web to load.
        pictures: Box<crate::pictures::Pictures>,
    },
    /// The labels the accounts' mail can be given, for the label and move
    /// menus.
    Labels(Vec<EmailAddress>, Attempt),
    /// People whose address or name holds its part, to pick as senders or
    /// recipients.
    People(PeopleFind),
    /// What to tell the person about: unread mail the `watched` views show
    /// that arrived since `since`, new social messages that get through
    /// their places' notices (when `social`), and reminders due in a
    /// stretch; and Social's count for the rail.
    Notices {
        watched: Vec<postrinch_commands::Watched>,
        since: postrinch_model::Timestamp,
        known: bool,
        social: bool,
        reminders: Option<(
            postrinch_model::Timestamp,
            postrinch_model::Timestamp,
            postrinch_commands::ReminderRules,
        )>,
    },
    /// The calendars, and the events between two moments.
    Calendar {
        from: postrinch_model::Timestamp,
        to: postrinch_model::Timestamp,
    },
    /// Social mode's views, the open view's places, and what the view
    /// panel offers.
    Social(crate::social_load::Ask),
    /// The open view's stream, and the thread open beside it.
    SocialStream(Box<crate::social_stream::StreamAsk>, Attempt),
    /// The post open in the reader, with its replies.
    SocialPost(crate::social_stream::MessageAt, Attempt),
}

/// Loading the views: what its notices are about, at launch too.
pub const LOAD_VIEWS: &str = "load the views";

/// How many kinds of request there are: [`Request::kind`] counts them.
const KINDS: usize = 11;

impl Request {
    /// Requests of the same kind replace each other; each is below
    /// [`KINDS`].
    fn kind(&self) -> usize {
        match self {
            Request::Lists { .. } => 0,
            Request::Accounts => 1,
            Request::Search { .. } => 2,
            Request::Thread { .. } => 3,
            Request::Labels(..) => 4,
            Request::People(_) => 5,
            Request::Calendar { .. } => 6,
            Request::Notices { .. } => 7,
            Request::Social(_) => 8,
            Request::SocialStream(..) => 9,
            Request::SocialPost(..) => 10,
        }
    }
}

/// Where the window sends what it wants loaded.
#[derive(Clone)]
pub struct Loader {
    /// The open thread and its labels: quick, and what the person waits on.
    quick: Sender<Request>,
    /// Lists, search and accounts: they can take seconds.
    slow: Sender<Request>,
}

impl Loader {
    /// Ask for something; an error when the loader has stopped.
    pub fn send(&self, request: Request) -> Result<(), &'static str> {
        let sent = match request {
            Request::Thread { .. }
            | Request::Labels(..)
            | Request::People(_)
            | Request::SocialStream(..)
            | Request::SocialPost(..) => self.quick.send(request),
            _ => self.slow.send(request),
        };
        sent.map_err(|_| "the loader has stopped")
    }
}

/// Start the loader's two threads.
pub fn start(commands: Commands, state: State) -> Result<Loader, String> {
    let spawn = |name: &str, commands: Commands| {
        let (tx, rx) = mpsc::channel();
        thread::Builder::new()
            .name(name.into())
            .spawn(move || serve(&commands, state, &rx))
            .map(|_| tx)
            .map_err(|e| format!("cannot start the loader: {e}"))
    };
    Ok(Loader {
        quick: spawn("loader-quick", commands.clone())?,
        slow: spawn("loader", commands)?,
    })
}

fn serve(commands: &Commands, state: State, rx: &Receiver<Request>) {
    let mut released: Option<Instant> = None;
    while let Ok(first) = rx.recv() {
        // Everything asked for meanwhile; the newest of each kind wins.
        let mut latest: [Option<Request>; KINDS] = Default::default();
        let k = first.kind();
        latest[k] = Some(first);
        while let Ok(more) = rx.try_recv() {
            let k = more.kind();
            latest[k] = Some(more);
        }
        for request in latest.into_iter().flatten() {
            let started = Instant::now();
            let what = format!("{request:?}");
            answer(commands, state, request);
            let took = started.elapsed();
            if took > SLOW {
                tracing::warn!("loading took {took:?}: {what}");
            }
        }
        // Lists and search let go of a lot; hand it back once they are in
        // (the first lists at startup, then at most every RELEASE_EVERY), or
        // the window keeps its size from the biggest load it ever made.
        if released.is_none_or(|at| at.elapsed() >= RELEASE_EVERY) {
            commands.release_memory();
            released = Some(Instant::now());
        }
    }
}

fn answer(commands: &Commands, state: State, request: Request) {
    // Each thing loaded is an attempt of its own: it failing is said until
    // that same thing loads. Search, the people found and the calendar's
    // events are each one thing in the window, whatever is asked of them.
    let load_all = |what: &'static str| state.error.start_unasked(what, "");
    match request {
        Request::Lists {
            view,
            shown,
            grouping,
            loading,
        } => {
            // Every action made by now shows in what is read next.
            let as_of = changes::made();
            // The list first, what the person waits on; the sidebar's
            // counts after.
            let page = match grouping {
                Grouping::Conversations => commands.list_view(&view, view.order, 0, shown),
                Grouping::Messages => commands.list_view_messages(&view, view.order, 0, shown),
            };
            // A list by words waits for the index (search_ready.rs): not
            // a failure, and not the rows of the list shown before.
            let page = match page {
                Err(e) if e.search_not_ready().is_some() => {
                    loading.done();
                    crate::search_ready::watch(commands, state);
                    state.list_waits.send(true);
                    state.page.send(None);
                    None
                }
                page => {
                    state.list_waits.send(false);
                    loading.ended(page)
                }
            };
            if let Some(page) = page {
                let key = crate::recent::ListKey { view, grouping };
                // Not a list the person has since left.
                if crate::recent::loaded(key, &page) {
                    state.page.send(Some(page));
                    state
                        .pending
                        .update_send(move |p| p.retain(|c| c.number > as_of));
                }
            }
            if let Some(sidebar) = load_all("load the sidebar").ended(commands.sidebar()) {
                state.sidebar.send(Some(sidebar));
            }
            if let Some(views) = load_all(LOAD_VIEWS).ended(commands.views()) {
                let saved: Vec<SavedView> = views.iter().map(|e| e.view.clone()).collect();
                state.views.send(views);
                let counts = load_all("count the views").ended(commands.view_counts(&saved));
                if let Some(counts) = counts {
                    state.view_counts.send(
                        counts
                            .into_iter()
                            .map(|t| (t.key.clone(), t))
                            .collect::<HashMap<_, _>>(),
                    );
                }
            }
            if let Some(outgoing) = load_all("load the outbox").ended(commands.outgoing()) {
                state.outgoing.send(outgoing);
            }
            if let Some(proposals) =
                load_all("load proposed rules").ended(commands.rule_proposals())
            {
                state.rules.proposals.send(proposals);
            }
            if let Some(proposals) =
                load_all("load proposed answers").ended(commands.answer_proposals())
            {
                state.invitations.proposals.send(proposals);
            }
            if let Some(proposals) =
                load_all("load proposed events").ended(commands.event_proposals())
            {
                state.calendar.proposals.send(proposals);
            }
            crate::social_proposals::load(commands, state);
        }
        Request::Accounts => {
            if let Some(accounts) = load_all("load the accounts").ended(commands.accounts()) {
                state.accounts.send(accounts);
            }
            let rows = crate::social_accounts::rows(commands);
            if let Some(rows) = load_all("load the social accounts").ended(rows) {
                state.social.accounts.list.send(rows);
            }
        }
        Request::Search { query: None, .. } => {
            state.search_waits.send(false);
            state.search_error.send(None);
            state.results.send(None);
        }
        Request::Search {
            query: Some((query, search)),
            accounts,
            grouping,
        } => {
            match commands.search_grouped(&query, &accounts, SEARCH_LIMIT, grouping) {
                Ok(results) => {
                    search.done();
                    state.search_waits.send(false);
                    state.search_error.send(None);
                    state.results.send(Some(results));
                }
                // Nothing was searched; the search itself says why.
                Err(postrinch_commands::CommandError::Invalid(why)) => {
                    state.search_waits.send(false);
                    state.search_error.send(Some(why));
                    state.results.send(Some(postrinch_commands::SearchResults {
                        query,
                        threads: Vec::new(),
                        more: false,
                        remote: None,
                    }));
                }
                // The index is being built: the window says so in place
                // of the results, and searches again when it is done.
                Err(e) if e.search_not_ready().is_some() => {
                    search.done();
                    crate::search_ready::watch(commands, state);
                    state.search_waits.send(true);
                    state.search_error.send(None);
                    state.results.send(Some(postrinch_commands::SearchResults {
                        query,
                        threads: Vec::new(),
                        more: false,
                        remote: None,
                    }));
                }
                Err(e) => {
                    state.search_waits.send(false);
                    search.failed(e);
                }
            }
        }
        Request::People(PeopleFind { part, except }) => {
            let people = commands.people(&part, &except, PEOPLE_LIMIT);
            if let Some(people) = load_all("look people up").ended(people) {
                state.people.send((part, people));
            }
        }
        Request::Thread { thread: None, .. } => state.thread.send(None),
        Request::Thread {
            thread: Some((account, thread, opened)),
            pictures,
        } => {
            if let Some(thread) = opened.ended(commands.read_thread(&account, &thread)) {
                // Rendered before the thread is shown, so its messages are
                // drawn once, as they look.
                if let Some(thread) = &thread {
                    state
                        .rendered
                        .send(crate::pictures::render(commands, thread, &pictures));
                    state
                        .thumbnails
                        .send(crate::attachments::thumbnails(commands, thread));
                    let (found, clashes) = crate::invitations::read(commands, thread);
                    state.invitations.clashes.send(clashes);
                    state.invitations.found.send(found);
                    state
                        .invitations
                        .shares
                        .send(crate::calendar_shares::read(commands, thread));
                }
                state.thread.send(thread);
            }
        }
        Request::Notices {
            watched,
            since,
            known,
            social,
            reminders,
        } => {
            let arrived = commands
                .arrived(&watched, since, known, 20)
                .unwrap_or_else(|e| {
                    tracing::warn!("looking for new mail to tell: {e}");
                    Vec::new()
                });
            let due = match reminders {
                Some((after, until, rules)) => commands
                    .reminders_due(after, until, &rules)
                    .unwrap_or_else(|e| {
                        tracing::warn!("looking for reminders: {e}");
                        Vec::new()
                    }),
                None => Vec::new(),
            };
            // The rail's count always; new messages only to be told.
            let social =
                match commands.social_notices(since.as_millis(), if social { 20 } else { 0 }) {
                    Ok(found) => {
                        state.social.noticed.send(found.noticed);
                        // The calls going always: one gone from them ended.
                        state.social.call.started.send(found.calls);
                        found.arrived
                    }
                    Err(e) => {
                        tracing::warn!("looking for what Social has to tell: {e}");
                        Vec::new()
                    }
                };
            tracing::debug!(
                "notices: {} arrived, {} social, {} due",
                arrived.len(),
                social.len(),
                due.len()
            );
            if !arrived.is_empty() || !social.is_empty() || !due.is_empty() {
                state.notices.found.send(crate::notify::Found {
                    arrived,
                    social,
                    due,
                });
            }
        }
        Request::Calendar { from, to } => {
            if let Some(calendars) = load_all("load the calendars").ended(commands.calendars()) {
                state.calendar.calendars.send(calendars);
            }
            let found = commands.events_between(&[], from, to);
            if let Some(found) = load_all("load the events").ended(found) {
                state.calendar.happenings.send(found);
            }
        }
        Request::Social(ask) => crate::social_load::answer(commands, state, ask),
        Request::SocialStream(ask, loading) => {
            crate::social_stream_load::answer(commands, state, *ask, loading);
        }
        Request::SocialPost(at, loading) => {
            crate::social_reader_load::answer(commands, state, at, loading);
        }
        Request::Labels(accounts, loading) => {
            let choices = accounts
                .into_iter()
                .map(|account| {
                    let choices = commands.label_choices(&account)?;
                    Ok::<_, postrinch_commands::CommandError>((account, choices))
                })
                .collect::<Result<Vec<_>, _>>();
            if let Some(choices) = loading.ended(choices) {
                state.label_choices.send(choices);
            }
        }
    }
}
