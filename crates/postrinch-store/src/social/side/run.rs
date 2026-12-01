//! A run: messages of a side that are here with none missing between.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

/// A message, as a place in its provider's timeline.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mark {
    /// When it was made, in the provider's whole seconds: it alone does
    /// not say which of two messages is the older.
    pub at: i64,
    /// The id it is kept under.
    pub id: String,
}

/// A side's run, by the newest and the oldest of its messages.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Run {
    top: Mark,
    bottom: Mark,
}

/// A side's newest page, as it was read; or several read one after the
/// other, from the newest down.
#[derive(Debug, Clone)]
pub struct NewestPage {
    /// Its messages, newest first, as the provider has them.
    pub marks: Vec<Mark>,
    /// The cursor of its newest, which events resume from.
    pub resume: Option<String>,
    /// Where the page after it starts; `None` when there is none.
    pub next: Option<String>,
}

impl NewestPage {
    /// Whether all of it is among the messages `here`.
    pub fn is_here(&self, here: &HashSet<String>) -> bool {
        self.marks.iter().all(|m| here.contains(&m.id))
    }
}

impl Run {
    /// The newest of its messages.
    pub fn top(&self) -> &Mark {
        &self.top
    }

    /// The oldest of its messages.
    pub fn bottom(&self) -> &Mark {
        &self.bottom
    }

    pub(super) fn new(top: Mark, bottom: Mark) -> Self {
        Self { top, bottom }
    }

    /// The run of one message.
    pub(super) fn only(mark: Mark) -> Self {
        Self::new(mark.clone(), mark)
    }

    /// The run of a page's messages (newest first, as the provider has
    /// them), where it is all there is. `None` when it has none.
    pub(super) fn of(page: &[Mark]) -> Option<Self> {
        Some(Self::new(page.first()?.clone(), page.last()?.clone()))
    }

    /// Whether a page (newest first) of a walk down from the newest has
    /// come to the run: to its top, or, if the provider no longer has
    /// that, to a message kept that is older.
    pub fn meets(&self, page: &[Mark], kept: impl Fn(&str) -> bool) -> bool {
        page.iter()
            .any(|m| m.id == self.top.id || (m.at < self.top.at && kept(&m.id)))
    }

    /// Whether a page (newest first), or pages read one after the other,
    /// and the run have a message in common, so that nothing is missing
    /// between the two: one of the run's ends, or a message kept that is
    /// inside of it.
    pub(super) fn joins(&self, page: &[Mark], kept: impl Fn(&str) -> bool) -> bool {
        page.iter().any(|m| {
            let inside = self.bottom.at < m.at && m.at < self.top.at;
            m.id == self.top.id || m.id == self.bottom.id || (inside && kept(&m.id))
        })
    }

    /// An event of `mark` that follows on from all up to here has come;
    /// `changed` is whether it may be an older one, edited or deleted.
    pub(super) fn came(&mut self, mark: &Mark, changed: bool) {
        // A page can be kept before the events of its messages come. Of the
        // top's second, the event may then be of one below the top, or even
        // the bottom: events resume from there, so the run goes up to no
        // more than it.
        if mark.at > self.top.at || (mark.at == self.top.at && !changed) {
            self.top = mark.clone();
        }
    }

    /// The run goes up to the top of a page that meets it, where it is not
    /// that far up already.
    pub(super) fn raise_to(&mut self, page: &[Mark]) {
        let Some(first) = page.first() else { return };
        if first.at > self.top.at || page.iter().any(|m| m.id == self.top.id) {
            self.top = first.clone();
        }
    }

    /// The run goes down to the last of `page`, which is all there is: not
    /// where all of that is of the top's second, and the top, which the
    /// provider no longer has, may be from below it.
    pub(super) fn end_at(&mut self, page: &[Mark]) {
        let Some(last) = page.last() else { return };
        if last.at < self.top.at || page.iter().any(|m| m.id == self.top.id) {
            self.bottom = last.clone();
        }
    }

    /// The run goes down to the bottom of a page, if it has messages.
    pub(super) fn lower_to(&mut self, page: &[Mark]) {
        if let Some(last) = page.last() {
            self.bottom = last.clone();
        }
    }
}
