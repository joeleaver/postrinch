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
use std::collections::HashSet;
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
    /// How far down the list was scrolled when they were noted.
    noted_top: Rc<Cell<f64>>,
    /// The message to bring into sight, by its row's element id, once it
    /// is laid out ([`Scrolled::show`]).
    wanted: Rc<RefCell<Option<String>>>,
    /// Counts the marks laid out after the rows: each new one is laid out
    /// once, and the list settles then ([`Scrolled::marks`]).
    marks: Signal<u64>,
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
            noted_top: Rc::default(),
            wanted: Rc::default(),
            marks: Signal::new(0),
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
    ///
    /// A layout that moved the messages in sight may not be settled yet:
    /// rinch sends a frame's scroll events after its layout and before the
    /// effects it set off, among them the one that settles a list that
    /// holds its place ([`Scrolled::hold`]). Until it has, what was in sight
    /// is left as it was noted, so [`Scrolled::settle`] still makes that
    /// shift, on top of whatever the person scrolled; and whether the list
    /// is at its newest is left too, as layout's clamp of a list that got
    /// shorter sends a scroll event that reads as the end.
    pub fn moved(&self) {
        if self.shift().is_some_and(|shift| shift != 0.0) {
            return;
        }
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

    /// Whether the row with element id `id` was in sight when the list
    /// last moved or settled.
    pub fn sees(&self, id: &str) -> bool {
        self.in_sight.borrow().iter().any(|(seen, _)| seen == id)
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

    /// Bring the message whose row's element id is `id` into sight, a third
    /// of the way down: now if it is laid out, else once it is (a load
    /// that brings it calls [`Scrolled::settle`]).
    pub fn show(&self, id: &str) {
        *self.wanted.borrow_mut() = Some(id.to_owned());
        self.settle();
        // Not laid out yet, and what changes may move nothing (a row
        // marked): a fresh mark is laid out, and settles the list then.
        if self.wanted.borrow().is_some() {
            self.mark_anew();
        }
    }

    /// The marks a list lays out after its rows, a fresh one each time it
    /// should settle once laid out (a load, a row to show): it renders one
    /// per number, which calls [`Scrolled::settle`] on its first layout.
    pub fn marks(&self) -> Signal<u64> {
        self.marks
    }

    /// Lay out a fresh mark, which settles the list once laid out.
    pub fn mark_anew(&self) {
        self.marks.update(|n| *n += 1);
    }

    /// To the newest, after the next layout.
    pub fn to_end(&self) {
        self.wanted.borrow_mut().take();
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
        if let Some(at) = self.wanted_top() {
            let wanted = (at - list.client_height() / 3.0).clamp(0.0, most);
            self.at_end.set(most - wanted <= NEAR_END);
            if wanted != top {
                list.set_scroll_top(wanted);
            }
            self.note_in_sight();
            return;
        }
        // At its newest it stays there, whatever moved above; read back,
        // what was in sight stays where it was.
        let wanted = match self.shift() {
            _ if self.at_end.get() => most,
            Some(shift) => {
                // Layout's clamp of a list that got shorter is no scroll of
                // the person's: the shift counts from where they were.
                let noted = self.noted_top.get();
                let from = if top >= most - 0.5 && noted > most {
                    noted
                } else {
                    top
                };
                let wanted = (from + shift).clamp(0.0, most);
                self.at_end.set(most - wanted <= NEAR_END);
                wanted
            }
            None => top,
        };
        if wanted != top {
            list.set_scroll_top(wanted);
        }
        self.note_in_sight();
    }

    /// How far down the list the row [`Scrolled::show`] asked for is, once
    /// it is laid out; it is asked for no more then.
    fn wanted_top(&self) -> Option<f64> {
        let id = self.wanted.borrow().clone()?;
        let top = self
            .placed_rows()
            .iter()
            .find(|row| row.id().as_ref() == Some(&id))?
            .top;
        self.wanted.borrow_mut().take();
        Some(top)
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
        self.noted_top.set(top);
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
pub fn sent_now(newest: &Shown, last: &Seen) -> bool {
    let m = newest.message();
    is_mine(m)
        && (!newest.item.posted
            || last
                .ever
                .iter()
                .any(|b| b.place == m.place && b.account.eq_ignore_ascii_case(&m.account)))
}

/// What a list showed: what it is of, its messages as last loaded, oldest
/// first, and every message it showed since it opened.
#[derive(Debug, Clone, PartialEq)]
pub struct Seen {
    of: String,
    shown: Vec<MessageAt>,
    ever: HashSet<MessageAt>,
}

impl Seen {
    /// `None` for a list that shows nothing.
    pub fn of<'a>(of: String, shown: impl IntoIterator<Item = &'a Shown>) -> Option<Self> {
        let shown: Vec<_> = shown.into_iter().map(|s| lasting(&s.item)).collect();
        let ever = shown.iter().cloned().collect();
        (!shown.is_empty()).then_some(Self { of, shown, ever })
    }

    /// This, shown after `last`: of the same list, what that showed was
    /// shown in it too.
    #[must_use]
    pub fn after(mut self, last: Option<Seen>) -> Self {
        if let Some(last) = last.filter(|last| last.of == self.of) {
            self.ever.extend(last.ever);
        }
        self
    }
}

/// How a list changed, for where it scrolls to.
#[derive(Debug, PartialEq)]
pub enum Moved {
    /// It is another list, or the first messages in it.
    Opened,
    /// Its newest message was never in it before.
    Arrived,
    /// Its oldest is another: older ones were put above it, or it went.
    Older,
    /// Neither. The newest may have gone, and the one before it be the
    /// newest now; or it was shown before, and is back.
    Same,
}

pub fn moved(last: Option<&Seen>, now: &Seen) -> Moved {
    match last {
        Some(last) if last.of == now.of => {
            if now.shown.last().is_some_and(|n| !last.ever.contains(n)) {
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

/// Where a stream goes once loaded.
#[derive(Debug, PartialEq)]
pub enum Go {
    /// To its newest.
    End,
    /// At its newest if it was, else where it is.
    Stay,
    /// What is in sight stays there.
    Hold,
}

/// Where a stream goes, `now` loaded after `last`, its newest `newest`.
pub fn stream_goes(last: Option<&Seen>, now: &Seen, newest: &Shown) -> Go {
    match moved(last, now) {
        Moved::Opened => Go::End,
        Moved::Arrived if last.is_some_and(|last| sent_now(newest, last)) => Go::End,
        Moved::Arrived | Moved::Same => Go::Stay,
        Moved::Older => Go::Hold,
    }
}

#[cfg(test)]
#[path = "social_scroll_tests.rs"]
mod tests;
