//! What closing the compose dialog asks when something was written: the
//! ×, Escape or a click on the backdrop, which may be a click meant for
//! the window behind. It is the quit question's dialog (`quit_dialog.rs`),
//! for one message: Discard on the left, Keep writing, and Keep as draft
//! on the right. Only Discard, here or in the dialog's footer, throws the
//! message away.

use rinch::prelude::*;

use crate::state::State;
use crate::ui::compose::{Form, send_or_keep};

/// Over the compose dialog, under the quit question, which may ask about
/// the same message.
const ABOVE_COMPOSE: i32 = 250;

/// What the question says, for a message with `subject`, from an agent
/// when `proposed`.
pub(super) fn hint(subject: &str, proposed: bool) -> String {
    let what = match subject.trim() {
        "" => "The message".to_owned(),
        s => format!("\u{201c}{s}\u{201d}"),
    };
    if proposed {
        format!(
            "{what} has changed and has not been sent or kept as a draft. \
             Discarding it removes the agent\u{2019}s message too."
        )
    } else {
        format!("{what} has not been sent or kept as a draft.")
    }
}

/// `asking` is the opening of the dialog that closing asks about. The
/// question shows only while that message is the one open, and is mounted
/// only while it asks, so that Escape goes to it and not to the dialog
/// under it.
#[component]
pub fn close_question(
    state: State,
    open: Signal<Option<Form>>,
    asking: Signal<Option<u64>>,
) -> NodeHandle {
    let stay = move || asking.set(None);
    let discard = move || {
        asking.set(None);
        state.discard_composed();
    };
    let keep = move || {
        asking.set(None);
        send_or_keep(state, open, false);
    };
    let proposed = move || {
        state
            .composing
            .with(|c| c.as_ref().is_some_and(|c| c.proposal.is_some()))
    };
    rsx! {
        div { class: "compose-question",
        if asking.get().is_some() && asking.get() == state.composing.with(|c| c.as_ref().map(|c| c.opening)) {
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
                        let subject = open.get().map(|f| f.subject.get()).unwrap_or_default();
                        hint(&subject, proposed())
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
