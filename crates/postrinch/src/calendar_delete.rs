//! Deleting the open event: its pane's Delete (Delete this time, Remove
//! from calendar) asks first (`ui/event_delete.rs`), as nothing brings an
//! event back once Google has deleted it and its guests were told.

use postrinch_commands::Happening;

use crate::actions::sync;
use crate::calendar_ui::organizes;
use crate::state::State;

/// Whether `a` and `b` are the same time of the same event.
fn same(a: &Happening, b: &Happening) -> bool {
    a.account == b.account && a.event.calendar == b.event.calendar && a.event.id == b.event.id
}

impl State {
    /// Ask before deleting the open event.
    pub fn ask_delete_event(self) {
        self.calendar.deleting.set(self.calendar.open.get());
    }

    /// Keep the event the person asked to delete.
    pub fn keep_event(self) {
        self.calendar.deleting.set(None);
    }

    /// Delete the event the person asked to delete and confirmed (this
    /// time alone, for one of a series), telling its guests.
    pub fn delete_event(self) {
        let Some(open) = self.calendar.deleting.get() else {
            return;
        };
        self.calendar.deleting.set(None);
        let attempt = self
            .error
            .start("delete an event", crate::calendar_ui::event_object(&open));
        let Some(handle) = sync() else {
            return attempt.failed(crate::invitations::OFF);
        };
        let (revision, opened, error) = (self.revision, self.calendar.open, self.error);
        let here = crate::actions::commands().map(|c| (*c).clone());
        // A guest taking it off its own calendar tells nobody.
        let tell = organizes(&open) && !open.event.attendees.is_empty();
        std::thread::spawn(move || {
            let done = handle.on_calendar(&open.account, async |sync| {
                sync.delete_event(&open.account, &open.event.calendar, &open.event.id, tell)
                    .await
            });
            match done {
                Ok(()) => {
                    attempt.done();
                    error.gone(crate::calendar_ui::event_gone(&open));
                    if let Some(here) = &here {
                        crate::calendar_proposals::settle_for(here, &open.account, &open.event.id);
                    }
                    // The pane closes if it still shows the deleted event.
                    opened.update_send(move |o| {
                        if o.as_ref().is_some_and(|o| same(o, &open)) {
                            *o = None;
                        }
                    });
                    revision.update_send(|n| *n += 1);
                }
                Err(e) => attempt.failed(crate::invitations::say(&e)),
            }
        });
    }
}
