//! "Delete this message?", asked before ⋯ › Delete… deletes one of the
//! person's messages, or takes back one not yet sent, or, where they
//! moderate, deletes someone else's. Cancel to the left, Delete rightmost.

use postrinch_commands::SocialItem;
use rinch::prelude::*;

use crate::social_stream_shown::{author_names, is_mine, written_text};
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
                    h2 { class: "dialog-title", {asked(&item).0} }
                    p { class: "sdelete-text", {quoted(&written_text(&item.message))} }
                    p { class: "dialog-hint", {asked(&item).1} }
                    div { class: "dialog-actions",
                        Button { variant: "default", size: "sm", onclick: move || deleting.set(None), "Cancel" }
                        Button { variant: "filled", color: "red", size: "sm", onclick: move || state.delete_social(), "Delete" }
                    }
                }
            }
        }
    }
}

/// What the dialog asks, and what it says under the message.
fn asked(item: &SocialItem) -> (String, String) {
    const GOES: &str = "It goes for everyone in the place, and can't be brought back.";
    if !item.posted {
        return (
            "Take back this message?".into(),
            "It hasn't been sent yet, so nobody will see it.".into(),
        );
    }
    if is_mine(&item.message) {
        return ("Delete this message?".into(), GOES.into());
    }
    let (handle, _) = author_names(&item.message.author);
    (
        format!("Delete {handle}'s message?"),
        format!("You moderate here, so you can delete what others wrote. {GOES}"),
    )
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
    use postrinch_commands::SocialItem;
    use postrinch_store::SocialMessage;

    use super::{asked, quoted};

    fn item(author: &str, posted: bool) -> SocialItem {
        SocialItem {
            message: SocialMessage {
                account: "sam@forumall.example".into(),
                place: "p".into(),
                id: "m1".into(),
                parent: None,
                author: author.into(),
                kind: "message".into(),
                created: 0,
                seq: 0,
                unread: false,
                mentions_me: false,
                deleted: false,
                message: serde_json::json!({}),
                reactions: Vec::new(),
            },
            posted,
            replies: 0,
            pending: None,
            apart: false,
            newest_unread_reply: None,
            quote: None,
        }
    }

    #[test]
    fn the_dialog_says_whose_message_goes() {
        assert_eq!(
            asked(&item("sam@forumall.example", true)).0,
            "Delete this message?"
        );
        assert_eq!(
            asked(&item("sam@forumall.example", false)).0,
            "Take back this message?"
        );
        let (title, hint) = asked(&item("bob@far.example", true));
        assert_eq!(title, "Delete bob's message?");
        assert!(hint.starts_with("You moderate here"), "{hint}");
    }

    #[test]
    fn the_dialog_quotes_the_message_on_one_line_and_shortened() {
        assert_eq!(quoted("one\n\ntwo  three"), "one two three");
        let long = "word ".repeat(60);
        let q = quoted(&long);
        assert!(q.ends_with('\u{2026}'));
        assert!(q.chars().count() <= 141);
    }
}
