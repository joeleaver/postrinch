//! Several conversations selected in the list, after
//! design/mockups/multi-select.html: what Ctrl-click, Shift-click and
//! Shift+arrows do to the selection, and what is left of it when the list
//! changes underneath. Kept apart from the window so it can be tested
//! alone; picking_ui.rs puts it on the window.
//!
//! The selection holds rows (conversations, or messages listed one at a
//! time), never positions: a selected conversation that new mail moves to
//! the top stays selected. A row that leaves the list leaves the
//! selection. Two or more selected is a batch, which the toolbar, the
//! keys and the right-click menu act on; one selected is simply the open
//! row, and none is nothing open ([`Settled`]).

use crate::ui::list::RowId;

/// The rows selected, and where Shift extends from.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Selection {
    /// In the list's order as it was when each was picked.
    picked: Vec<RowId>,
    /// The row Shift-click and Shift+arrows extend from: the last one
    /// Ctrl-clicked, or where a range began.
    anchor: Option<RowId>,
    /// The far end of the range Shift+arrows move.
    end: Option<RowId>,
}

/// What a selection comes to in the list as it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Settled {
    /// Two or more: a batch.
    Many(Vec<RowId>),
    /// One: it is the open row.
    One(RowId),
    /// None: nothing is open.
    Nothing,
}

impl Selection {
    /// Whether there is a batch to keep: two or more picked, before
    /// looking at what is listed.
    pub fn is_batch(&self) -> bool {
        self.picked.len() >= 2
    }

    /// The rows picked that `list` still shows, in its order.
    pub fn within(&self, list: &[RowId]) -> Vec<RowId> {
        list.iter()
            .filter(|row| self.picked.contains(row))
            .cloned()
            .collect()
    }

    /// What the selection comes to in `list`.
    pub fn settled(&self, list: &[RowId]) -> Settled {
        let mut rows = self.within(list);
        match rows.len() {
            0 => Settled::Nothing,
            1 => Settled::One(rows.remove(0)),
            _ => Settled::Many(rows),
        }
    }

    /// The row Shift extends from, as `list` shows it: the anchor while it
    /// is listed, else the nearest selected row still listed, after it in
    /// the order they were picked, else before it.
    pub fn anchor_in(&self, list: &[RowId]) -> Option<RowId> {
        let anchor = self.anchor.as_ref()?;
        if list.contains(anchor) {
            return Some(anchor.clone());
        }
        let listed = |row: &&RowId| list.contains(row);
        match self.picked.iter().position(|r| r == anchor) {
            Some(at) => self.picked[at + 1..]
                .iter()
                .find(listed)
                .or_else(|| self.picked[..at].iter().rev().find(listed))
                .cloned(),
            None => self.picked.iter().find(listed).cloned(),
        }
    }

    /// Ctrl-click (Cmd on macOS): add `row`, or take it out. With nothing
    /// picked and a row `open`, the open row is picked too, so the first
    /// Ctrl-click makes a batch of the two.
    pub fn toggle(&mut self, list: &[RowId], open: Option<&RowId>, row: RowId) {
        self.start_from(list, open);
        match self.picked.iter().position(|r| *r == row) {
            Some(at) => {
                self.picked.remove(at);
            }
            None => self.picked.push(row.clone()),
        }
        self.anchor = Some(row.clone());
        self.end = Some(row);
        self.in_order(list);
    }

    /// Shift-click: the rows from the anchor (or the open row) to `to`, in
    /// the list's order. With `add` (Ctrl+Shift-click) they join what is
    /// picked; else they are all that is.
    pub fn range(&mut self, list: &[RowId], open: Option<&RowId>, to: RowId, add: bool) {
        let from = self
            .anchor_in(list)
            .or_else(|| open.filter(|o| list.contains(o)).cloned())
            .unwrap_or_else(|| to.clone());
        let span = span(list, &from, &to);
        if !add {
            self.picked.clear();
        }
        for row in span {
            if !self.picked.contains(&row) {
                self.picked.push(row);
            }
        }
        self.anchor = Some(from);
        self.end = Some(to);
        self.in_order(list);
    }

    /// Shift+↓ (`by` 1) or Shift+↑ (-1): move the range's far end a row,
    /// from the anchor, or from the open row when nothing is picked. The
    /// range is then all that is picked.
    pub fn extend(&mut self, list: &[RowId], open: Option<&RowId>, by: isize) {
        let anchor = match self.anchor_in(list).filter(|_| !self.picked.is_empty()) {
            Some(anchor) => anchor,
            None => match open.filter(|o| list.contains(o)) {
                Some(open) => open.clone(),
                None => return,
            },
        };
        let end = self
            .end
            .clone()
            .filter(|e| !self.picked.is_empty() && list.contains(e))
            .unwrap_or_else(|| anchor.clone());
        let Some(at) = list.iter().position(|r| *r == end) else {
            return;
        };
        let next = (at as isize + by).clamp(0, list.len() as isize - 1) as usize;
        let end = list[next].clone();
        self.picked = span(list, &anchor, &end);
        self.anchor = Some(anchor);
        self.end = Some(end);
    }

    /// The far end of the range Shift+arrows move, while there is one.
    pub fn end(&self) -> Option<&RowId> {
        self.end.as_ref().filter(|_| !self.picked.is_empty())
    }

    /// Let go of every row.
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// Before changing a selection of nothing: start it from the open row.
    fn start_from(&mut self, list: &[RowId], open: Option<&RowId>) {
        if self.picked.is_empty()
            && let Some(open) = open.filter(|o| list.contains(o))
        {
            self.picked.push(open.clone());
            self.anchor = Some(open.clone());
        }
    }

    /// Keep the picked rows in the list's order, those it no longer shows
    /// where they were.
    fn in_order(&mut self, list: &[RowId]) {
        let listed = self.within(list);
        let mut listed = listed.into_iter();
        for row in self.picked.iter_mut() {
            if list.contains(row)
                && let Some(next) = listed.next()
            {
                *row = next;
            }
        }
    }
}

/// The rows from `a` to `b` in `list`, either way round, in its order.
fn span(list: &[RowId], a: &RowId, b: &RowId) -> Vec<RowId> {
    let at = |row: &RowId| list.iter().position(|r| r == row);
    match (at(a), at(b)) {
        (Some(i), Some(j)) => list[i.min(j)..=i.max(j)].to_vec(),
        (_, Some(j)) => vec![list[j].clone()],
        (Some(i), None) => vec![list[i].clone()],
        (None, None) => Vec::new(),
    }
}

#[cfg(test)]
#[path = "picking_tests.rs"]
mod tests;
