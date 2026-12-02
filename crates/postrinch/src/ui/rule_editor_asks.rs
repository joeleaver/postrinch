//! What the rule editor asks, in its place while it asks: before a rule
//! that forwards mail is saved, before a rule is deleted, and before an
//! agent's proposed rule or change is discarded.

use std::rc::Rc;

use rinch::prelude::*;

use crate::rule_draft::Draft;
use crate::rules_ui::RuleAsk;
use crate::state::State;
use crate::ui::ask::{Ask, ask};
use crate::ui::rule_editor_notes as notes;

/// The question's title, hint and red button, for `ask` about `draft`.
pub(crate) fn says(ask: RuleAsk, draft: &Draft) -> (String, String, &'static str) {
    match ask {
        RuleAsk::Delete => {
            let name = match draft.name.trim() {
                "" => "this rule".to_owned(),
                n => format!("the rule \u{201c}{n}\u{201d}"),
            };
            (
                format!("Delete {name}?"),
                "It stops acting on mail from now on; mail it already changed stays as it is. \
                 This can\u{2019}t be undone."
                    .to_owned(),
                "Delete rule",
            )
        }
        RuleAsk::Discard => {
            let what = if draft.id == 0 { "rule" } else { "change" };
            (
                format!("Discard the agent\u{2019}s proposed {what}?"),
                "Nothing is saved, and the proposal goes.".to_owned(),
                "Discard",
            )
        }
    }
}

#[component]
pub fn rule_editor_asks(state: State) -> NodeHandle {
    let ui = state.rules;
    let read = move |which: fn((String, String, &'static str)) -> String| {
        let asked = ui.asking.get();
        ui.draft
            .with(|d| asked.zip(d.as_ref()).map(|(a, d)| which(says(a, d))))
            .unwrap_or_default()
    };
    let removal = ask(
        __scope,
        "rule-question",
        Ask {
            asking: Rc::new(move || ui.asking.with(Option::is_some)),
            title: Rc::new(move || read(|s| s.0)),
            hint: Rc::new(move || read(|s| s.1)),
            keep: "Cancel",
            act: Rc::new(move || read(|s| s.2.to_owned())),
            cancel: Rc::new(move || ui.asking.set(None)),
            confirm: Rc::new(move || ui.confirm_ask()),
        },
    );
    rsx! {
        div { class: "rule-questions",
        Modal {
            opened_fn: move || ui.confirm_forward.get(),
            onclose: move || ui.confirm_forward.set(false),
            title: "",
            size: "sm",
            div { class: "dialog",
                h2 { class: "dialog-title", "This rule sends mail out of your account" }
                p { class: "dialog-hint", {move || notes::forward_text(ui)} }
                p { class: "dialog-hint", "Turning the rule off or deleting it stops the forwarding." }
                div { class: "dialog-actions",
                    Button { variant: "default", size: "sm", onclick: move || ui.confirm_forward.set(false), "Cancel" }
                    Button { variant: "filled", size: "sm", onclick: move || ui.save(true), "Save and forward" }
                }
            }
        }
        {removal}
        }
    }
}

#[cfg(test)]
#[path = "rule_editor_asks_tests.rs"]
mod tests;
