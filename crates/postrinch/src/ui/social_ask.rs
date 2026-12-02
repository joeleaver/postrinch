//! The note under a group asked to join, after the Joining mockup: what to
//! say to its managers, who sees it, why it was refused, and Cancel, Send.
//! Once sent it cannot be taken back, so Cancel is then Close.

use rinch::prelude::*;
use rinch::untracked;

use crate::social_directory::GroupAt;
use crate::social_shown::uri_provider;
use crate::state::State;

/// The note, while it is open and the group is one to `ask`.
pub fn ask_note(
    __scope: &mut RenderScope,
    state: State,
    at: &GroupAt,
    ask: Memo<bool>,
) -> NodeHandle {
    let wanted = at.clone();
    let open = Memo::new(move || {
        let is_open = state.social.join.notes.with(|n| n.contains_key(&wanted));
        (is_open && ask.get()).then(|| wanted.clone())
    });
    rsx! {
        div {
            // A keyed loop, not `if let` (rinch#2105).
            for at in open.get() {
                div { key: at.uri.clone(), {note(__scope, state, at.clone())} }
            }
        }
    }
}

#[component]
fn note(state: State, at: GroupAt) -> NodeHandle {
    let ui = state.social.join;
    let just_opened = untracked(|| ui.note_opened.with(|o| o.as_ref() == Some(&at)));
    if just_opened {
        ui.note_opened.set(None);
    }
    let (read, refused, sent) = (at.clone(), at.clone(), at.clone());
    let text = Memo::new(move || {
        ui.notes
            .with(|n| n.get(&read).map(|n| n.text.clone()).unwrap_or_default())
    });
    let trouble = Memo::new(move || ui.notes.with(|n| n.get(&refused)?.trouble.clone()));
    let sending = Memo::new(move || ui.busy.with(|b| b.contains(&sent)));
    let provider = uri_provider(&at.uri).unwrap_or_default();
    let (types, closes, sends) = (at.clone(), at.clone(), at);
    let field = rsx! {
        div { class: "sask-text",
            Textarea {
                spellcheck: true,
                placeholder: "A note to its managers (optional)",
                disabled: {|| sending.get()},
                value_fn: move || text.get(),
                oninput: {
                    let types = types.clone();
                    move |v: String| state.type_ask(&types, v)
                },
            }
        }
    };
    // Only as the person opens it: built again later (the filter, a return
    // to All channels), it would take what they are typing elsewhere.
    if just_opened && let Some(area) = field.query_selector("textarea") {
        area.focus();
    }
    rsx! {
        div { class: "sask",
            {field}
            p { class: "sask-hint",
                {format!("Asking tells {provider} who you are. Its managers see the note with your request.")}
            }
            for why in trouble.get() {
                div { key: why.clone(), class: "sjoin-trouble", role: "alert", {why.clone()} }
            }
            div { class: "sask-actions",
                Button {
                    variant: "default",
                    size: "sm",
                    onclick: move || state.close_ask(&closes),
                    {|| if sending.get() { "Close" } else { "Cancel" }}
                }
                Button {
                    variant: "filled",
                    size: "sm",
                    loading: {|| sending.get()},
                    onclick: {
                        let sends = sends.clone();
                        move || state.send_ask(&sends)
                    },
                    "Send"
                }
            }
        }
    }
}

pub const CSS: &str = r#"
.sask { display: flex; flex-direction: column; max-width: 520px; margin: 2px 14px 8px 58px; }
.sask-text .rinch-textarea__input { height: 62px; min-height: 62px; padding: 7px 10px; font-size: 13px; resize: none; }
.sask-hint { margin: 4px 0 0; color: var(--muted); font-size: 12px; }
.sask .sjoin-trouble { margin-top: 8px; }
.sask-actions { display: flex; justify-content: flex-end; gap: 8px; margin-top: 8px; }
"#;

#[cfg(test)]
#[path = "social_ask_tests.rs"]
mod tests;
