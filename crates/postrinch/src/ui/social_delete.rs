//! "Delete this message?", asked before ⋯ › Delete… deletes one of the
//! person's messages, or takes back one not yet sent. Cancel to the left,
//! Delete rightmost.

use rinch::prelude::*;

use crate::social_stream_shown::written_text;
use crate::state::State;

#[component]
pub fn social_delete_dialog(state: State) -> NodeHandle {
    let deleting = state.social.stream.deleting;
    rsx! {
        Modal {
            opened_fn: move || deleting.get().is_some(),
            onclose: move || deleting.set(None),
            title: "",
            size: "sm",
            // A keyed loop, not `if let` (rinch#2105).
            for item in deleting.get() {
                div { key: format!("{}|{}", item.message.place, item.message.id), class: "dialog",
                    h2 { class: "dialog-title",
                        {if item.posted { "Delete this message?" } else { "Take back this message?" }}
                    }
                    p { class: "sdelete-text", {quoted(&written_text(&item.message))} }
                    p { class: "dialog-hint",
                        {if item.posted {
                            "It goes for everyone in the place, and can't be brought back."
                        } else {
                            "It hasn't been sent yet, so nobody will see it."
                        }}
                    }
                    div { class: "dialog-actions",
                        Button { variant: "default", size: "sm", onclick: move || deleting.set(None), "Cancel" }
                        Button { variant: "filled", color: "red", size: "sm", onclick: move || state.delete_social(), "Delete" }
                    }
                }
            }
        }
    }
}

/// The message's first words, as the dialog shows them.
fn quoted(text: &str) -> String {
    const MAX: usize = 140;
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= MAX {
        line
    } else {
        let cut: String = line.chars().take(MAX).collect();
        format!("{}\u{2026}", cut.trim_end())
    }
}

pub const CSS: &str = r#"
.sdelete-text { margin: 0 0 8px; padding: 8px 10px; border-left: 3px solid var(--line); color: var(--ink-2); font-size: 13px; }
"#;

#[cfg(test)]
mod tests {
    use super::quoted;

    #[test]
    fn the_dialog_quotes_the_message_on_one_line_and_shortened() {
        assert_eq!(quoted("one\n\ntwo  three"), "one two three");
        let long = "word ".repeat(60);
        let q = quoted(&long);
        assert!(q.ends_with('\u{2026}'));
        assert!(q.chars().count() <= 141);
    }
}
