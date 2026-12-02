//! "Delete this event?", asked before the event pane's Delete, Delete this
//! time or Remove from calendar deletes it (`calendar_delete.rs`).

use std::rc::Rc;

use postrinch_commands::Happening;
use rinch::prelude::*;

use crate::calendar_ui::organizes;
use crate::state::State;
use crate::ui::ask::{Ask, ask};
use crate::ui::calendar_view::summary;

/// What the question says about `h`: its title, its hint and the red
/// button's words, as the pane's button named it.
pub(crate) fn says(h: &Happening) -> (String, String, &'static str) {
    let name = format!("\u{201c}{}\u{201d}", summary(h));
    const FINAL: &str = "This can\u{2019}t be undone.";
    if !organizes(h) {
        // A guest takes off the time open, as an organizer deletes it.
        return if h.event.repeating {
            (
                format!("Remove this time of {name} from your calendar?"),
                format!("The other times stay. Nobody is told. {FINAL}"),
                "Remove",
            )
        } else {
            (
                format!("Remove {name} from your calendar?"),
                format!("Nobody is told. {FINAL}"),
                "Remove",
            )
        };
    }
    let guests = h
        .event
        .attendees
        .iter()
        .filter(|g| g.mailbox.address.key() != h.account.key())
        .count();
    let told = match guests {
        0 => String::new(),
        1 => "Its guest is told it is cancelled. ".to_owned(),
        n => format!("Its {n} guests are told it is cancelled. "),
    };
    if h.event.repeating {
        (
            format!("Delete this time of {name}?"),
            format!("{told}The other times stay. {FINAL}"),
            "Delete this time",
        )
    } else {
        (
            format!("Delete {name}?"),
            format!("{told}{FINAL}"),
            "Delete",
        )
    }
}

#[component]
pub fn event_delete(state: State) -> NodeHandle {
    let deleting = state.calendar.deleting;
    let read = move |which: fn(&Happening) -> String| {
        deleting.with(|d| d.as_ref().map(which).unwrap_or_default())
    };
    ask(
        __scope,
        "event-delete-question",
        Ask {
            asking: Rc::new(move || deleting.with(Option::is_some)),
            title: Rc::new(move || read(|h| says(h).0)),
            hint: Rc::new(move || read(|h| says(h).1)),
            keep: "Keep it",
            act: Rc::new(move || read(|h| says(h).2.to_owned())),
            cancel: Rc::new(move || state.keep_event()),
            confirm: Rc::new(move || state.delete_event()),
        },
    )
}

#[cfg(test)]
#[path = "event_delete_tests.rs"]
mod tests;
