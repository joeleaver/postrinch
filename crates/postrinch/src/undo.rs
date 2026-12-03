//! Undo, after design/mockups/multi-select.html: the newest action the
//! person took, on one conversation or a batch, taken back in one step by
//! Ctrl+Z or the reading pane's Undo.
//!
//! An action is one or more changes (a move is a label given and a place
//! left). The changes thread keeps what each change made, message by
//! message, and takes exactly that back (`Commands::undo`): undoing
//! marking twelve conversations read, three of them read already, leaves
//! those three read. Until the lists have the undo it shows as the way
//! back for each row, worked out from how the row looked before the
//! action ([`way_back`]).

use std::collections::HashMap;

use postrinch_commands::ThreadAction;
use postrinch_model::ThreadSummary;

use crate::state::State;
use crate::ui::list::RowId;

/// The newest action, to undo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Undo {
    /// Its changes' numbers.
    numbers: Vec<u64>,
    /// How it shows taken back: the rows and the action that shows each
    /// way back, in the order to show them.
    shown: Vec<(Vec<RowId>, ThreadAction)>,
}

#[cfg(test)]
impl Undo {
    /// An undo of change `number`, shown as nothing, for tests that need
    /// one waiting.
    pub(crate) fn waiting(number: u64) -> Self {
        Undo {
            numbers: vec![number],
            shown: Vec::new(),
        }
    }
}

impl State {
    /// Do `plan` (rows, and what to do to them, in order) as one action
    /// the person can undo. `said` is what the reading pane says of it
    /// once it is done, with Undo: for a batch that leaves the list.
    pub fn act_planned(self, plan: Vec<(Vec<RowId>, ThreadAction)>, said: Option<String>) {
        self.error.drop_said();
        let before: HashMap<RowId, ThreadSummary> = plan
            .iter()
            .flat_map(|(rows, _)| rows.iter())
            .filter_map(|row| Some((row.clone(), self.summary_of(row)?)))
            .collect();
        let mut numbers = Vec::new();
        let mut shown = Vec::new();
        for (rows, action) in plan {
            shown.extend(way_back(&action, &rows, &before));
            if let Some(number) = self.change(rows, action) {
                numbers.push(number);
            }
        }
        if numbers.is_empty() {
            return;
        }
        shown.reverse();
        self.picking.undo.set(Some(Undo { numbers, shown }));
        self.picking.told.set(said);
    }

    /// Take back the newest action. Whether there was one.
    pub fn undo_last(self) -> bool {
        let Some(undo) = self.picking.undo.get() else {
            return false;
        };
        self.picking.undo.set(None);
        self.picking.told.set(None);
        let mut last = 0;
        for (rows, action) in undo.shown {
            last = self.show_only(rows, action);
        }
        self.take_back(undo.numbers, last);
        true
    }
}

/// How the rows show `action` taken back, from how each looked before it:
/// the rows grouped by the action that shows their way back. A row the
/// action left as it was has none.
pub(crate) fn way_back(
    action: &ThreadAction,
    rows: &[RowId],
    before: &HashMap<RowId, ThreadSummary>,
) -> Vec<(Vec<RowId>, ThreadAction)> {
    let mut groups: Vec<(Vec<RowId>, ThreadAction)> = Vec::new();
    for row in rows {
        let Some(back) = back_for(action, before.get(row)) else {
            continue;
        };
        match groups.iter_mut().find(|(_, a)| *a == back) {
            Some((group, _)) => group.push(row.clone()),
            None => groups.push((vec![row.clone()], back)),
        }
    }
    groups
}

/// The action that shows `action` taken back on a row that looked like
/// `was`. Filing is always taken back; a flag or label only where the
/// action changed it.
fn back_for(action: &ThreadAction, was: Option<&ThreadSummary>) -> Option<ThreadAction> {
    use ThreadAction as A;
    let unread = was.map(|s| s.unread_count > 0);
    let starred = was.map(|s| s.starred);
    let has = |label: &String| was.map(|s| s.labels.contains(label));
    match action {
        A::Archive => Some(A::MoveToInbox),
        A::MoveToInbox => Some(A::Archive),
        A::Trash => Some(A::Untrash),
        A::Untrash => Some(A::Trash),
        A::MarkRead => (unread?).then_some(A::MarkUnread),
        A::MarkUnread => (!unread?).then_some(A::MarkRead),
        A::Star => (!starred?).then_some(A::Unstar),
        A::Unstar => (starred?).then_some(A::Star),
        A::AddLabel(label) => (!has(label)?).then(|| A::RemoveLabel(label.clone())),
        A::RemoveLabel(label) => (has(label)?).then(|| A::AddLabel(label.clone())),
    }
}

/// What the reading pane says once `action` is done to `n` rows:
/// "Archived 12 conversations.". `messages` when mail is listed one
/// message at a time. `place` names where a move went.
pub(crate) fn said(action: &ThreadAction, n: usize, messages: bool, place: Option<&str>) -> String {
    let what = match (messages, n) {
        (true, 1) => "message",
        (true, _) => "messages",
        (false, 1) => "conversation",
        (false, _) => "conversations",
    };
    if let Some(place) = place {
        return format!("Moved {n} {what} to {place}.");
    }
    match action {
        ThreadAction::Archive => format!("Archived {n} {what}."),
        ThreadAction::MoveToInbox => format!("Moved {n} {what} to the inbox."),
        ThreadAction::Trash => format!("Moved {n} {what} to the trash."),
        ThreadAction::Untrash => format!("Restored {n} {what} from the trash."),
        ThreadAction::MarkRead => format!("Marked {n} {what} read."),
        ThreadAction::MarkUnread => format!("Marked {n} {what} unread."),
        ThreadAction::Star => format!("Starred {n} {what}."),
        ThreadAction::Unstar => format!("Unstarred {n} {what}."),
        ThreadAction::AddLabel(_) => format!("Labelled {n} {what}."),
        ThreadAction::RemoveLabel(_) => format!("Took the label off {n} {what}."),
    }
}

#[cfg(test)]
#[path = "undo_tests.rs"]
mod tests;
