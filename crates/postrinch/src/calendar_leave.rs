//! Leaving an event being made or changed (DESIGN.md "Calendar"). The
//! editor is in the pane, not a dialog, so another event, a calendar's
//! sharing, + Event, an agent's change or a reminder's click can each want
//! the pane while the form holds the person's work. A form left as it
//! opened goes without a word; one with changes stays, and the person is
//! asked whether to keep editing or drop the change, as quitting asks
//! (`ui/leave_event.rs`).

use postrinch_commands::Happening;
use postrinch_model::EmailAddress;
use rinch::prelude::*;
use rinch::{Effect, untracked};

use crate::calendar_edit::Form;
use crate::state::State;

/// What would take the pane from the form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Leave {
    /// Show an event, or nothing.
    Open(Option<Box<Happening>>),
    /// Show who a calendar (its account and id) is shared with.
    Panel(EmailAddress, String),
    /// Edit another form; `close` closes the event open, which otherwise
    /// shows again once the editor closes.
    Edit { form: Box<Form>, close: bool },
}

impl State {
    /// Do `then` at once when the form open has nothing to lose; otherwise
    /// keep the form and ask.
    pub fn leave_edit(self, then: Leave) {
        let unsaved = untracked(|| {
            self.calendar
                .editing
                .with(|e| e.as_ref().is_some_and(Form::unsaved))
        });
        if unsaved {
            self.calendar.leaving.set(Some(then));
        } else {
            self.go(then);
        }
    }

    /// Keep the form, and leave the pane as it is.
    pub fn keep_editing(self) {
        self.calendar.leaving.set(None);
    }

    /// Drop the change, and do what was asked.
    pub fn drop_edit(self) {
        if let Some(then) = self.calendar.leaving.get() {
            self.calendar.leaving.set(None);
            self.go(then);
        }
    }

    fn go(self, then: Leave) {
        batch(|| match then {
            Leave::Open(happening) => {
                self.calendar.editing.set(None);
                self.calendar.answering.set(None);
                self.calendar.open.set(happening.map(|h| *h));
            }
            Leave::Panel(account, calendar) => self.show_calendar_panel(&account, &calendar),
            Leave::Edit { form, close } => {
                if close {
                    self.calendar.open.set(None);
                }
                self.calendar.editing.set(Some(*form));
            }
        });
    }

    /// Once the form has nothing to lose while the question is up (it was
    /// saved), do what was asked.
    pub fn watch_leaving(self) {
        Effect::new(move || {
            let lost = self
                .calendar
                .editing
                .with(|e| e.as_ref().is_some_and(Form::unsaved));
            if !lost && self.calendar.leaving.with(Option::is_some) {
                untracked(|| self.drop_edit());
            }
        });
    }
}

#[cfg(test)]
#[path = "calendar_leave_tests.rs"]
mod tests;
