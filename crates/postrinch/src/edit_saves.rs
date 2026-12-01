//! What Mail's view panel and Social's do alike with a view: how they keep
//! what is changed in them, and what they can take back of it. Changes are
//! saved a moment after the last one (`SAVE_AFTER`), and at once when the
//! panel or the window closes.

use std::thread;
use std::time::Duration;

use rinch::core::reactive::on_cleanup;
use rinch::{Effect, Signal, untracked};

use crate::state::State;

/// How long after the last change a panel's changes are saved.
const SAVE_AFTER: Duration = Duration::from_millis(600);

/// How many changes a panel has seen, and how many of them are saved.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Saves {
    changes: u64,
    saved: u64,
}

impl Saves {
    /// A change was made. Returns its number.
    pub fn change(&mut self) -> u64 {
        self.changes += 1;
        self.changes
    }

    /// Everything changed so far is saved.
    pub fn all_saved(&mut self) {
        self.saved = self.changes;
    }

    /// Whether something changed is not saved yet.
    pub fn waiting(&self) -> bool {
        self.saved != self.changes
    }

    /// Whether change `n`, whose moment has come, is the last one and is
    /// not saved yet.
    pub fn due(&self, n: u64) -> bool {
        self.changes == n && self.waiting()
    }
}

/// What the left button of a view panel's foot does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Removal {
    /// Delete one of the person's views (asked first: it can't be undone).
    Delete,
    /// Put a built-in view back as it first was.
    PutBack,
}

impl Removal {
    pub fn label(self) -> &'static str {
        match self {
            Self::Delete => "Delete view",
            Self::PutBack => "Back to the original",
        }
    }
}

/// Set `due` to change `n` once `SAVE_AFTER` has passed.
pub fn save_soon(due: Signal<u64>, n: u64) {
    let timer = thread::Builder::new()
        .name("view-save".into())
        .spawn(move || {
            thread::sleep(SAVE_AFTER);
            due.update_send(move |d| *d = n);
        });
    if let Err(e) = timer {
        // Kept when the panel closes instead.
        tracing::warn!("cannot time saving a view: {e}");
    }
}

impl State {
    /// Save both panels' changes a moment after the last one, and what is
    /// left of them when the window closes.
    pub fn save_edits_as_they_come(self) {
        Effect::new(move || {
            let due = self.save_due.get();
            let waiting = untracked(|| {
                self.view_edit
                    .with(|e| e.as_ref().is_some_and(|e| e.saves.due(due)))
            });
            if waiting {
                untracked(|| self.keep_edit());
            }
        });
        Effect::new(move || {
            let due = self.social.edit_due.get();
            let waiting = untracked(|| {
                self.social
                    .edit
                    .with(|e| e.as_ref().is_some_and(|e| e.saves.due(due)))
            });
            if waiting {
                untracked(|| self.keep_social_edit());
            }
        });
        on_cleanup(move || {
            self.keep_edit();
            self.keep_social_edit();
        });
    }

    /// The panel on the view `key` closes: what could not be kept of it is
    /// said in the title bar, as the panel can't say it any more.
    pub(crate) fn told_kept(self, key: &str, saves: &Saves, trouble: Option<String>) {
        let attempt = self.error.start_unasked("keep a view", key);
        match trouble.filter(|_| saves.waiting()) {
            Some(why) => attempt.failed(format!("The view\u{2019}s changes were not kept: {why}")),
            None => attempt.done(),
        }
    }
}

#[cfg(test)]
#[path = "edit_saves_tests.rs"]
mod tests;
