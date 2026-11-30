//! Where a stream or thread is scrolled to: at its newest message when it
//! opens, following new ones while the newest shows or when the new one is
//! the person's own, and otherwise left where the person is reading.

use std::cell::{Cell, OnceCell};
use std::rc::Rc;

use rinch::Effect;
use rinch::prelude::*;

use crate::social_stream::MessageAt;
use crate::social_stream_shown::{Shown, is_mine};

/// How near its end, in pixels, a list still shows its newest.
const NEAR_END: f64 = 40.0;

/// A scrolled list and the mark after its last message.
#[derive(Clone)]
pub struct Scrolled {
    list: Rc<OnceCell<NodeHandle>>,
    end: NodeHandle,
    at_end: Rc<Cell<bool>>,
}

impl Scrolled {
    /// `end` goes last in the list, which [`Scrolled::list_is`] then names.
    pub fn new(end: NodeHandle) -> Self {
        Self {
            list: Rc::new(OnceCell::new()),
            end,
            at_end: Rc::new(Cell::new(true)),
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

    /// The list was scrolled.
    pub fn moved(&self) {
        if let Some(list) = self.list.get() {
            let left = list.scroll_height() - list.client_height() - list.scroll_top();
            self.at_end.set(left <= NEAR_END);
        }
    }

    /// The list, or what is in it, changed size: one at its newest stays so.
    pub fn stay(&self) {
        if self.at_end.get() {
            self.end.scroll_into_view();
        }
    }

    /// To the newest, after the next layout.
    pub fn to_end(&self) {
        self.at_end.set(true);
        self.end.scroll_into_view();
    }

    /// Another message is the newest.
    pub fn arrived(&self, newest: &Shown) {
        if self.at_end.get() || is_mine(newest.message()) {
            self.to_end();
        }
    }

    /// Messages were put above the one with the element id `id`: show it at
    /// the top again, as it was.
    pub fn keep_at_top(&self, id: &str) {
        let Some(was) = self
            .list
            .get()
            .and_then(|l| l.query_selector(&format!("#{id}")))
        else {
            return;
        };
        // Coming up from the end puts it at the top edge rather than the
        // bottom one.
        self.end.scroll_into_view();
        was.scroll_into_view();
        self.at_end.set(false);
    }
}

/// What a list showed last: what it is of, and its oldest and newest.
#[derive(Debug, Clone, PartialEq)]
pub struct Ends {
    pub of: String,
    pub oldest: MessageAt,
    pub newest: MessageAt,
}

/// How a list changed, for where it scrolls to.
#[derive(Debug, PartialEq)]
pub enum Moved {
    /// It is another list, or the first messages in it.
    Opened,
    /// A newer message than the newest came.
    Arrived,
    /// Older ones were put above the oldest.
    Older,
    /// Neither end changed.
    Same,
}

pub fn moved(last: Option<&Ends>, now: &Ends) -> Moved {
    match last {
        Some(last) if last.of == now.of => {
            if last.newest != now.newest {
                Moved::Arrived
            } else if last.oldest != now.oldest {
                Moved::Older
            } else {
                Moved::Same
            }
        }
        _ => Moved::Opened,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ends(of: &str, oldest: &str, newest: &str) -> Ends {
        let at = |id: &str| MessageAt {
            account: "sam@forumall.example".into(),
            place: "general".into(),
            id: id.into(),
        };
        Ends {
            of: of.into(),
            oldest: at(oldest),
            newest: at(newest),
        }
    }

    #[test]
    fn a_list_knows_opening_from_a_new_message_and_from_older_ones() {
        let now = ends("rust", "b", "d");
        assert_eq!(moved(None, &now), Moved::Opened);
        assert_eq!(moved(Some(&now), &now), Moved::Same);
        assert_eq!(moved(Some(&now), &ends("rust", "a", "d")), Moved::Older);
        assert_eq!(moved(Some(&now), &ends("rust", "b", "e")), Moved::Arrived);
        // The newest page is kept to a length: both ends move.
        assert_eq!(moved(Some(&now), &ends("rust", "c", "e")), Moved::Arrived);
        // Another tab with the same newest message.
        assert_eq!(
            moved(Some(&now), &ends("rust|general", "a", "d")),
            Moved::Opened
        );
    }
}
