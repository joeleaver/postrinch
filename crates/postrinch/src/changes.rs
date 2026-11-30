//! Changing mail from the window: archive, trash, read, star, label.
//!
//! An action is shown at once and made on a thread of its own, in the order
//! the person acted: [`State::act`] records it as pending, which the lists
//! and the reader apply over what they loaded, then hands it to the changes
//! thread, which makes it in the store (and so the outbox) and asks for the
//! changes to be sent. A pending action is dropped once a list load that
//! began after it was made has arrived (the loader does this, by [`made`]):
//! that load already shows it, and a load still running from before cannot
//! bring an archived thread back meanwhile.

use std::cell::OnceCell;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, SendError, Sender};
use std::thread;

use postrinch_commands::{Commands, MessageRef, ThreadAction, ThreadRef, ThreadRow};
use postrinch_model::{SystemLabel, ThreadSummary};
use tokio::sync::Notify;

use crate::notice_board::Attempt;
use crate::notice_object::{Object, Thing};
use crate::reading::AfterMove;
use crate::state::State;
use crate::ui::list::{RowId, id_of, row_ids};

/// What the person is told when the changes thread is not running.
const OFF: &str = "Changes cannot be made.";

/// The newest action the changes thread has made, by its number.
static MADE: AtomicU64 = AtomicU64::new(0);

thread_local! {
    static CHANGES: OnceCell<Sender<Asked>> = const { OnceCell::new() };
}

/// An action, numbered in the order the person took them, on whole
/// conversations or, one message at a time, on single messages.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub number: u64,
    pub rows: Vec<RowId>,
    pub action: ThreadAction,
}

impl Change {
    /// Whether the change reaches what `row` shows: its whole conversation
    /// was changed, or the very message it is.
    pub fn covers(&self, row: &RowId) -> bool {
        self.rows
            .iter()
            .any(|(a, t, m)| *a == row.0 && *t == row.1 && (m.is_none() || *m == row.2))
    }
}

/// A change, and its attempt to be made.
type Asked = (Change, Attempt);

/// The newest action made in the store; a load that begins after reading
/// this shows every action up to it.
pub fn made() -> u64 {
    MADE.load(Ordering::Acquire)
}

/// Start the changes thread. `send` wakes sync's sender, when sync runs.
pub fn start(commands: Commands, state: State, send: Option<Arc<Notify>>) {
    let (tx, rx) = mpsc::channel();
    let spawned = thread::Builder::new()
        .name("changes".into())
        .spawn(move || serve(&commands, state, send.as_deref(), &rx));
    match spawned {
        Ok(_) => CHANGES.with(|c| {
            if c.set(tx).is_err() {
                tracing::error!("the changes thread was started twice");
            }
        }),
        Err(e) => state
            .error
            .start_unasked("start the changes thread", "")
            .failed(format!("Changes cannot be made: {e}")),
    }
}

fn serve(commands: &Commands, state: State, send: Option<&Notify>, rx: &Receiver<Asked>) {
    while let Ok(first) = rx.recv() {
        let mut batch = vec![first];
        batch.extend(rx.try_iter());
        for (change, attempt) in batch {
            let threads: Vec<ThreadRef> = change
                .rows
                .iter()
                .filter(|(_, _, m)| m.is_none())
                .map(|(a, t, _)| (a.clone(), t.clone()))
                .collect();
            let messages: Vec<MessageRef> = change
                .rows
                .iter()
                .filter_map(|(a, _, m)| Some((a.clone(), m.clone()?)))
                .collect();
            let made = commands
                .act(&threads, &change.action)
                .and_then(|()| commands.act_messages(&messages, &change.action));
            if let Err(e) = &made {
                tracing::error!("{:?} failed: {e}", change.action);
            }
            attempt.ended(made.map_err(|e| format!("That change was not made: {e}")));
            MADE.store(change.number, Ordering::Release);
        }
        if let Some(send) = send {
            send.notify_one();
        }
        state.revision.update_send(|n| *n += 1);
    }
}

impl State {
    /// Do `action` to `rows` (conversations, or single messages): shown at
    /// once, made in the background. When it takes the open row out of the
    /// list, what opens next follows the person's setting.
    pub fn act(self, rows: Vec<RowId>, action: ThreadAction) {
        self.error.drop_said();
        self.change(rows, action);
    }

    /// [`act`](Self::act), when it is Postrinch's own doing: marking read
    /// what has been open a while.
    pub fn change(self, rows: Vec<RowId>, action: ThreadAction) {
        if rows.is_empty() {
            return;
        }
        let sender = CHANGES.with(|c| c.get().cloned());
        let attempt = self.error.start_each_unasked(
            "change mail",
            rows.iter()
                .map(|row| Object::new(format!("{action:?} {row:?}")).of(Thing::account(&row.0))),
        );
        let Some(sender) = sender else {
            return attempt.failed(OFF);
        };
        let leaving = removes(&action, &self.listing());
        let number = self.pending.with(|p| p.last().map_or(made(), |c| c.number)) + 1;
        let change = Change {
            number,
            rows,
            action,
        };
        let next = match self.selected.get() {
            Some(open) if leaving && change.covers(&open) => match self.after_move.get() {
                AfterMove::OpenNext => Some(next_after(self, &change)),
                AfterMove::BackToList => Some(None),
            },
            _ => None,
        };
        self.pending.update(|p| p.push(change.clone()));
        if let Some(next) = next {
            self.select(next);
        }
        if let Err(SendError((_, attempt))) = sender.send((change, attempt)) {
            attempt.failed(OFF);
        }
    }

    /// Do `action` to the open thread, if one is open.
    pub fn act_on_open(self, action: ThreadAction) {
        if let Some(open) = self.selected.get() {
            self.act(vec![open], action);
        }
    }

    /// Whether a pending action takes `row` out of what is listed.
    pub fn pending_removal(self, row: &RowId) -> bool {
        let listing = self.listing();
        self.pending.with(|p| {
            p.iter().filter(|c| c.covers(row)).fold(false, |gone, c| {
                if removes(&c.action, &listing) {
                    true
                } else if restores(&c.action) {
                    false
                } else {
                    gone
                }
            })
        })
    }

    /// What the list shows now, as far as filing goes.
    fn listing(self) -> Listing {
        Listing {
            searching: self.search.get().is_some(),
            inbox: self.shows_label(SystemLabel::Inbox),
            trash: self.shows_label(SystemLabel::Trash),
            labels: self.shown_label_ids(),
        }
    }

    /// A row with the pending actions that reach it applied.
    pub fn patched(self, mut row: ThreadRow) -> ThreadRow {
        let id = id_of(&row);
        self.pending.with(|p| {
            for change in p.iter().filter(|c| c.covers(&id)) {
                patch(&mut row.summary, &change.action);
            }
        });
        row
    }
}

/// Show a pending action on a thread's summary: what it does to read,
/// starred and the labels it was given. Where the thread is filed shows by
/// whether it stays listed.
pub fn patch(summary: &mut ThreadSummary, action: &ThreadAction) {
    match action {
        ThreadAction::MarkRead => summary.unread_count = 0,
        ThreadAction::MarkUnread => summary.unread_count = summary.unread_count.max(1),
        ThreadAction::Star => summary.starred = true,
        ThreadAction::Unstar => summary.starred = false,
        ThreadAction::AddLabel(label) if !summary.labels.contains(label) => {
            summary.labels.push(label.clone());
        }
        ThreadAction::RemoveLabel(label) => summary.labels.retain(|l| l != label),
        _ => {}
    }
}

/// What the list shows, as far as filing goes.
struct Listing {
    searching: bool,
    /// The view shows the inbox, or the trash.
    inbox: bool,
    trash: bool,
    /// The person's labels the view names, by the provider's ids.
    labels: Vec<String>,
}

/// Whether `action` takes a thread out of the listing.
fn removes(action: &ThreadAction, listing: &Listing) -> bool {
    let filed = !listing.searching;
    match action {
        ThreadAction::Trash => !filed || !listing.trash,
        ThreadAction::Untrash => filed && listing.trash,
        ThreadAction::Archive => filed && listing.inbox,
        ThreadAction::RemoveLabel(label) => filed && listing.labels.contains(label),
        _ => false,
    }
}

/// Whether `action` undoes an earlier removal.
fn restores(action: &ThreadAction) -> bool {
    matches!(
        action,
        ThreadAction::MoveToInbox | ThreadAction::Untrash | ThreadAction::AddLabel(_)
    )
}

/// The row to open once what `leaving` changes leaves the list: the one
/// after the open one, else the one before it, else none.
fn next_after(state: State, leaving: &Change) -> Option<RowId> {
    let ids = row_ids(state);
    let open = state.selected.get()?;
    let at = ids.iter().position(|id| *id == open)?;
    ids[at + 1..]
        .iter()
        .chain(ids[..at].iter().rev())
        .find(|id| !leaving.covers(id))
        .cloned()
}
