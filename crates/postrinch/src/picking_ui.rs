//! Several conversations selected, on the window (picking.rs has the
//! rules): what a click does with Ctrl or Shift held, what the toolbar,
//! the keys and the menus act on, and keeping the selection in step with
//! the list as it changes underneath.

use postrinch_commands::ThreadAction;
use postrinch_model::{SystemLabel, ThreadSummary};
use rinch::prelude::*;
use rinch::{Effect, batch};

use crate::picking::{Selection, Settled};
use crate::state::State;
use crate::ui::list::{RowId, row_ids};

/// The selection, and what goes with it.
#[derive(Clone, Copy)]
pub struct Picking {
    pub rows: Signal<Selection>,
    /// The newest action, for Ctrl+Z and the reading pane's Undo.
    pub undo: Signal<Option<crate::undo::Undo>>,
    /// What the reading pane says of the last batch, with Undo, until the
    /// person opens or picks something.
    pub told: Signal<Option<String>>,
    /// The rows the person asked to trash, while asked to confirm.
    pub trashing: Signal<Option<Vec<RowId>>>,
    /// Whether the toolbar's Move to menu is open.
    pub moving: Signal<bool>,
    /// The row last pressed with the right button: what the right-click
    /// menu is about.
    pub menu_row: Signal<Option<RowId>>,
    /// Whether the right-click menu is open.
    pub menu_open: Signal<bool>,
}

impl Picking {
    pub fn new() -> Self {
        Self {
            rows: Signal::new(Selection::default()),
            undo: Signal::new(None),
            told: Signal::new(None),
            trashing: Signal::new(None),
            moving: Signal::new(false),
            menu_row: Signal::new(None),
            menu_open: Signal::new(false),
        }
    }
}

/// Which rows a menu acts on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Acting {
    /// The toolbar's and the keys': the selection, else the open row.
    Targets,
    /// The right-click menu's: the selection when the row pressed is in
    /// it, else that row alone.
    MenuRow,
}

impl State {
    /// A click on a row: alone it opens the row; with Ctrl (Cmd) it adds
    /// or takes out the row; with Shift it picks the range to it.
    pub fn click_row(self, row: RowId) {
        let held = get_click_context().modifiers;
        let ctrl = held.ctrl || held.meta;
        if !ctrl && !held.shift {
            return self.open_row(row);
        }
        let list = row_ids(self);
        let open = self.selected.get();
        self.picking.rows.update(|s| {
            if held.shift {
                s.range(&list, open.as_ref(), row, ctrl);
            } else {
                s.toggle(&list, open.as_ref(), row);
            }
        });
        self.settle(&list);
    }

    /// Shift+↓ (`by` 1) or Shift+↑ (-1): grow or shrink the range.
    pub fn extend_picking(self, by: isize) -> bool {
        let list = row_ids(self);
        let open = self.selected.get();
        let before = self.picking.rows.get();
        self.picking
            .rows
            .update(|s| s.extend(&list, open.as_ref(), by));
        if self.picking.rows.get() == before {
            return false;
        }
        self.settle(&list);
        true
    }

    /// Let go of the selection. Whether there was a batch to let go of.
    pub fn let_go(self) -> bool {
        if !matches!(self.settled(), Settled::Many(_)) {
            return false;
        }
        self.picking.rows.update(Selection::clear);
        true
    }

    /// What the selection comes to in the list as shown.
    pub fn settled(self) -> Settled {
        self.picking.rows.with(|s| s.settled(&row_ids(self)))
    }

    /// The rows of a batch, in the list's order; none when there is no
    /// batch.
    pub fn picked(self) -> Vec<RowId> {
        match self.settled() {
            Settled::Many(rows) => rows,
            _ => Vec::new(),
        }
    }

    /// The row Shift extends from, while there is a batch.
    pub fn picking_anchor(self) -> Option<RowId> {
        if !self.picking.rows.with(Selection::is_batch) {
            return None;
        }
        self.picking.rows.with(|s| s.anchor_in(&row_ids(self)))
    }

    /// What `acting` acts on.
    pub fn acting_on(self, acting: Acting) -> Vec<RowId> {
        let picked = self.picked();
        match acting {
            Acting::Targets if !picked.is_empty() => picked,
            Acting::Targets => self.selected.get().into_iter().collect(),
            Acting::MenuRow => match self.picking.menu_row.get() {
                Some(row) if picked.contains(&row) => picked,
                Some(row) => vec![row],
                None => Vec::new(),
            },
        }
    }

    /// What the toolbar and the keys act on: the batch, else the open row.
    pub fn targets(self) -> Vec<RowId> {
        self.acting_on(Acting::Targets)
    }

    /// The rows' summaries as shown, pending actions applied.
    pub fn summaries(self, rows: &[RowId]) -> Vec<ThreadSummary> {
        rows.iter().filter_map(|row| self.summary_of(row)).collect()
    }

    /// A row's summary as shown: as listed, or the open one's.
    pub fn summary_of(self, row: &RowId) -> Option<ThreadSummary> {
        if let Some(found) = crate::ui::list::find_row(self, row) {
            return Some(found.summary);
        }
        (self.selected.get().as_ref() == Some(row))
            .then(|| crate::ui::thread_actions::open_summary(self))
            .flatten()
    }

    /// Do `action` to `rows`, as one action to undo. Trashing two or more
    /// asks first. An action that takes a batch out of the list lets go
    /// of it, and the reading pane says what was done.
    pub fn act_on(self, rows: Vec<RowId>, action: ThreadAction) {
        if rows.len() >= 2 && action == ThreadAction::Trash {
            self.picking.trashing.set(Some(rows));
            return;
        }
        self.act_rows(rows, vec![action], None);
    }

    /// Do `actions` to `rows`, in order, as one action to undo; `place`
    /// names where a move goes.
    pub fn act_rows(self, rows: Vec<RowId>, actions: Vec<ThreadAction>, place: Option<&str>) {
        let plan = actions.into_iter().map(|a| (rows.clone(), a)).collect();
        self.act_plan(plan, place);
    }

    /// Do `plan` as one action to undo (undo.rs), letting go of a batch it
    /// takes out of the list.
    pub fn act_plan(self, plan: Vec<(Vec<RowId>, ThreadAction)>, place: Option<&str>) {
        let mut rows: Vec<RowId> = Vec::new();
        for (group, _) in &plan {
            for row in group {
                if !rows.contains(row) {
                    rows.push(row.clone());
                }
            }
        }
        let Some((_, first)) = plan.first() else {
            return;
        };
        // A batch that leaves the list: let go of it, and say what was
        // done where it showed.
        let said = (rows.len() >= 2 && plan.iter().any(|(_, a)| self.takes_out(a))).then(|| {
            let messages = rows.iter().all(|r| r.2.is_some());
            crate::undo::said(first, rows.len(), messages, place)
        });
        if said.is_some() {
            self.picking.rows.update(Selection::clear);
        }
        self.act_planned(plan, said);
    }

    /// Ask the selection to follow the list: two or more is a batch and
    /// nothing is open; one is opened; none closes what was open.
    fn settle(self, list: &[RowId]) {
        let settled = self.picking.rows.with(|s| s.settled(list));
        match settled {
            Settled::Many(_) => batch(|| {
                self.picking.told.set(None);
                self.whole_conversation.set(false);
                self.selected.set(None);
            }),
            Settled::One(row) => self.select(Some(row)),
            Settled::Nothing => self.select(None),
        }
    }

    /// Keep the selection in step with the list: a batch the list no
    /// longer shows two of settles to the one left, or to none. Only on a
    /// list that has loaded, so a list on its way (a filter typed) does
    /// not let go of it meanwhile.
    pub fn watch_picking(self) {
        Effect::new(move || {
            if !self.picking.rows.with(Selection::is_batch) {
                return;
            }
            let loaded = if self.search.get().is_some() {
                self.results.with(Option::is_some)
            } else {
                self.page.with(Option::is_some)
            };
            if !loaded {
                return;
            }
            let list = row_ids(self);
            let settled = self.picking.rows.with(|s| s.settled(&list));
            if !matches!(settled, Settled::Many(_)) {
                // Settling to one opens it, and to none closes what was
                // open; either lets go of the rest.
                untracked(|| self.settle(&list));
            }
        });
    }

    /// Whether `action` takes a row out of the list shown.
    pub fn takes_out(self, action: &ThreadAction) -> bool {
        crate::changes::removes(action, &self.listing())
    }

    /// What moving rows out of where they are listed takes: out of the
    /// trash while looking at it, out of the inbox, or off the person's
    /// labels the view shows; elsewhere (a search, All mail), out of the
    /// inbox, as Gmail's Move to does.
    pub fn leaving(self) -> Vec<ThreadAction> {
        if self.search.get().is_none() {
            if self.shows_label(SystemLabel::Trash) {
                return vec![ThreadAction::Untrash];
            }
            if !self.shows_label(SystemLabel::Inbox) {
                let labels = self.shown_label_ids();
                if !labels.is_empty() {
                    return labels.into_iter().map(ThreadAction::RemoveLabel).collect();
                }
            }
        }
        vec![ThreadAction::Archive]
    }
}

#[cfg(test)]
#[path = "picking_ui_tests.rs"]
pub(crate) mod tests;
