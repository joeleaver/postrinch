//! What closing the compose dialog asks when something was written: the
//! ×, Escape or a click on the backdrop, which may be a click meant for
//! the window behind; and what its footer's Discard asks when something
//! would be lost. It is the quit question's dialog (`quit_dialog.rs`),
//! for one message: Discard on the left, Keep writing, and Keep as draft
//! on the right. Only Discard, here or in the dialog's footer, throws the
//! message away. Opening another message over one with changes asks the
//! same; the other opens once this one is discarded or kept.

use rinch::prelude::*;

use crate::state::State;
use crate::ui::compose::send_or_keep;

/// Over the compose dialog, under the quit question, which may ask about
/// the same message.
const ABOVE_COMPOSE: i32 = 250;

/// What the question says, for a message with `subject`, from an agent
/// when `proposed`, `changed` or not since it opened, with another
/// message waiting to open when `waiting`.
pub(super) fn hint(subject: &str, proposed: bool, changed: bool, waiting: bool) -> String {
    let what = match subject.trim() {
        "" => "The message".to_owned(),
        s => format!("\u{201c}{s}\u{201d}"),
    };
    let then = if waiting {
        " The other message opens once this one is discarded or kept."
    } else {
        ""
    };
    let said = if proposed && !changed {
        format!("{what} is an agent\u{2019}s message waiting for you. Discarding it removes it.")
    } else if proposed {
        format!(
            "{what} has changed and has not been sent or kept as a draft. \
             Discarding it removes the agent\u{2019}s message too."
        )
    } else {
        format!("{what} has not been sent or kept as a draft.")
    };
    said + then
}

/// `asking` is the opening of the dialog that closing asks about. The
/// question shows while that message is the one open, or while another
/// waits to open over the message open (never with none open, as it
/// reads that message's form), and is mounted only while it asks, so that
/// Escape goes to it and not to the dialog under it.
#[component]
pub fn close_question(state: State, asking: Signal<Option<u64>>) -> NodeHandle {
    let open = state.composer.form;
    let stay = move || {
        asking.set(None);
        state.keep_writing();
    };
    let discard = move || {
        asking.set(None);
        let next = state.take_waiting();
        state.discard_composed();
        state.open_waiting(next);
    };
    let keep = move || {
        asking.set(None);
        let next = state.take_waiting();
        send_or_keep(state, open, false);
        state.open_waiting(next);
    };
    let waiting = move || state.composer.waiting.with(Option::is_some);
    // Only while a message is open: its form is what the question reads.
    let shown = move || {
        let opening = state.composing.with(|c| c.as_ref().map(|c| c.opening));
        opening.is_some() && (waiting() || asking.get() == opening)
    };
    let proposed = move || {
        state
            .composing
            .with(|c| c.as_ref().is_some_and(|c| c.proposal.is_some()))
    };
    rsx! {
        div { class: "compose-question",
        if shown() {
        Modal {
            opened: true,
            z_index: ABOVE_COMPOSE,
            onclose: stay,
            title: "",
            size: "lg",
            div { class: "dialog",
                h2 { class: "dialog-title", "Discard this message?" }
                p { class: "dialog-hint",
                    {move || {
                        let form = open.get();
                        let subject = form.as_ref().map(|f| f.subject.get()).unwrap_or_default();
                        hint(&subject, proposed(), form.is_some_and(|f| f.changed()), waiting())
                    }}
                }
                div { class: "dialog-actions",
                    Button { variant: "subtle", color: "red", size: "sm", onclick: discard, "Discard" }
                    span { class: "compose-footer-gap" }
                    Button { variant: "default", size: "sm", onclick: stay, "Keep writing" }
                    Button { variant: "filled", size: "sm", onclick: keep, "Keep as draft" }
                }
            }
        }
        }
        }
    }
}

#[cfg(test)]
#[path = "compose_close_tests.rs"]
mod tests;
