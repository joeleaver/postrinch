//! Where a stream or thread is scrolled to: at its newest message when it
//! opens, following new ones while the newest shows or when the new one is
//! the person's own, and otherwise left where the person is reading.
//!
//! A list that holds its place ([`Scrolled::hold`]) keeps the messages in
//! sight where they are when anything above them changes: messages put
//! there, taken away or drawn again, a line at the list's top. It notes
//! how far down the list each message in sight is, and after a layout that
//! moved them scrolls by as much. That is how far down the list, not the
//! window, so whatever the person scrolled meanwhile stays scrolled.

use std::cell::{Cell, OnceCell, RefCell};
use std::rc::Rc;

use rinch::prelude::*;
use rinch::{Effect, untracked};

use crate::social_stream::MessageAt;
use crate::social_stream_shown::{Shown, is_mine, lasting};

/// How near its end, in pixels, a list still shows its newest.
const NEAR_END: f64 = 40.0;

/// A scrolled list and the mark after its last message.
#[derive(Clone)]
pub struct Scrolled {
    list: Rc<OnceCell<NodeHandle>>,
    /// The element whose children are the list's rows, in a list that
    /// holds its place.
    rows: Rc<OnceCell<NodeHandle>>,
    end: NodeHandle,
    at_end: Rc<Cell<bool>>,
    /// The messages in sight, by their rows' element ids, and how far down
    /// the list each is. None while the list is on its way to its end.
    in_sight: Rc<RefCell<Vec<(String, f64)>>>,
}

impl Scrolled {
    /// `end` goes last in the list, which [`Scrolled::list_is`] then names.
    pub fn new(end: NodeHandle) -> Self {
        Self {
            list: Rc::new(OnceCell::new()),
            rows: Rc::new(OnceCell::new()),
            end,
            at_end: Rc::new(Cell::new(true)),
            in_sight: Rc::default(),
        }
    }

    pub fn list_is(&self, list: &NodeHandle) {
        // Set once: a list is built once.
        if self.list.set(list.clone()).is_err() {
            return;
        }
        // The composer under it grows (the tray, a longer message, "Posting
        // to") and shrinks: the newest stays in sight.
        let bounds = list.bounds_signal();
        let height = Memo::new(move || bounds.with(|b| b.height));
        let scrolled = self.clone();
        Effect::new(move || {
            height.get();
            scrolled.stay();
        });
    }

    /// Hold the list's place, `rows` being the element whose children are
    /// its rows: those with an id are its messages.
    pub fn hold(&self, rows: &NodeHandle) {
        if self.rows.set(rows.clone()).is_err() {
            return;
        }
        // Where the end is changes with the height of what is above it.
        let bounds = self.end.bounds_signal();
        let scrolled = self.clone();
        Effect::new(move || {
            bounds.get();
            untracked(|| scrolled.settle());
        });
    }

    /// The list was scrolled.
    pub fn moved(&self) {
        if let Some(list) = self.list.get() {
            let left = list.scroll_height() - list.client_height() - list.scroll_top();
            self.at_end.set(left <= NEAR_END);
        }
        self.note_in_sight();
    }

    /// Whether the newest shows, or is about to.
    pub fn at_end(&self) -> bool {
        self.at_end.get()
    }

    /// How far down the list is scrolled.
    pub fn top(&self) -> f64 {
        self.list.get().map_or(0.0, NodeHandle::scroll_top)
    }

    /// The list, or what is in it, changed size: one at its newest stays so.
    pub fn stay(&self) {
        if self.at_end.get() {
            self.to_end();
        }
    }

    /// To the newest, after the next layout.
    pub fn to_end(&self) {
        self.at_end.set(true);
        self.in_sight.borrow_mut().clear();
        self.end.scroll_into_view();
    }

    /// A message that was not in the list before is its newest.
    pub fn arrived(&self, newest: &Shown) {
        if self.at_end.get() || is_mine(newest.message()) {
            self.to_end();
        }
    }

    /// The list was laid out: what was in sight goes back to where it was,
    /// or the newest into sight where that is what to show.
    pub fn settle(&self) {
        let Some(list) = self.list.get() else { return };
        if list.layout_pending() {
            // What changed since is laid out next, and then this is called.
            return;
        }
        let most = (list.scroll_height() - list.client_height()).max(0.0);
        let top = list.scroll_top();
        let wanted = match self.shift() {
            Some(shift) => (top + shift).clamp(0.0, most),
            None if self.at_end.get() => most,
            None => top,
        };
        if wanted != top {
            list.set_scroll_top(wanted);
        }
        self.note_in_sight();
    }

    /// How much further down the list the first still there of the
    /// messages in sight is than it was.
    fn shift(&self) -> Option<f64> {
        let was = self.in_sight.borrow();
        if was.is_empty() {
            return None;
        }
        let rows = self.placed_rows();
        was.iter().find_map(|(id, was)| {
            let row = rows.iter().find(|row| row.id().as_ref() == Some(id))?;
            Some(row.top - was)
        })
    }

    /// Note which messages are in sight, and where.
    fn note_in_sight(&self) {
        let Some(list) = self.list.get() else { return };
        if self.rows.get().is_none() || list.layout_pending() {
            return;
        }
        let top = list.scroll_top();
        let bottom = top + list.client_height();
        let rows = self.placed_rows();
        let mut seen: Vec<(String, f64)> = rows
            .iter()
            .filter(|row| row.top + row.height > top && row.top < bottom)
            .filter_map(|row| Some((row.id()?, row.top)))
            .collect();
        // The oldest message last: older ones put above it may take it into
        // their run, and its name and face with it, so its text moves in it.
        let oldest = rows.iter().find_map(Placed::id);
        if seen.first().map(|(id, _)| id) == oldest.as_ref() && !seen.is_empty() {
            seen.rotate_left(1);
        }
        *self.in_sight.borrow_mut() = seen;
    }

    /// The rows as last laid out.
    fn placed_rows(&self) -> Vec<Placed> {
        let Some(rows) = self.rows.get() else {
            return Vec::new();
        };
        let above = rows.get_layout_bounds().map_or(0.0, |(_, y, _, _)| y);
        rows.children()
            .into_iter()
            .filter_map(|node| {
                let (_, y, _, height) = node.get_layout_bounds()?;
                Some(Placed {
                    node,
                    top: f64::from(above + y),
                    height: f64::from(height),
                })
            })
            .collect()
    }
}

/// A row and where it is in the list.
struct Placed {
    node: NodeHandle,
    top: f64,
    height: f64,
}

impl Placed {
    /// The element id of a message's row.
    fn id(&self) -> Option<String> {
        self.node.get_attribute("id").filter(|id| !id.is_empty())
    }
}

/// Whether a list scrolls to its newest message, which was not in it before,
/// wherever the person is in it: they sent it. One of theirs that a page of
/// a place nothing was shown of brought was written some other time.
pub fn sent_now(newest: &Shown, before: &[Shown]) -> bool {
    let m = newest.message();
    is_mine(m)
        && (!newest.item.posted
            || before.iter().any(|s| {
                let b = s.message();
                b.place == m.place && b.account.eq_ignore_ascii_case(&m.account)
            }))
}

/// What a list showed last: what it is of, and its messages, oldest first.
#[derive(Debug, Clone, PartialEq)]
pub struct Seen {
    of: String,
    shown: Vec<MessageAt>,
}

impl Seen {
    /// `None` for a list that shows nothing.
    pub fn of<'a>(of: String, shown: impl IntoIterator<Item = &'a Shown>) -> Option<Self> {
        let shown: Vec<_> = shown.into_iter().map(|s| lasting(&s.item)).collect();
        (!shown.is_empty()).then_some(Self { of, shown })
    }
}

/// How a list changed, for where it scrolls to.
#[derive(Debug, PartialEq)]
pub enum Moved {
    /// It is another list, or the first messages in it.
    Opened,
    /// Its newest message was not in it before.
    Arrived,
    /// Its oldest is another: older ones were put above it, or it went.
    Older,
    /// Neither. The newest may have gone, and the one before it be the
    /// newest now.
    Same,
}

pub fn moved(last: Option<&Seen>, now: &Seen) -> Moved {
    match last {
        Some(last) if last.of == now.of => {
            if now.shown.last().is_some_and(|n| !last.shown.contains(n)) {
                Moved::Arrived
            } else if last.shown.first() != now.shown.first() {
                Moved::Older
            } else {
                Moved::Same
            }
        }
        _ => Moved::Opened,
    }
}

#[cfg(test)]
#[path = "social_scroll_tests.rs"]
mod tests;
