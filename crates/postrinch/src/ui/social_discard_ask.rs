//! Discard, asked first: the question, then the way back and Discard,
//! the confirming button rightmost with the way back to its left. The
//! editor's bar asks so before a draft or the changes to a post go
//! (social_writer_bar.rs), and a row of Drafts before its draft goes
//! (social_drafts.rs).

use rinch::prelude::*;

/// The question `question`, with `keep`, which asks nothing more, and
/// `discard`, which does it, as their buttons say.
pub fn discard_ask(
    __scope: &mut RenderScope,
    question: Memo<String>,
    keep: Memo<&'static str>,
    discard: Memo<&'static str>,
    on_keep: impl Fn() + 'static,
    on_discard: impl Fn() + 'static,
) -> NodeHandle {
    rsx! {
        div { class: "discard-ask", role: "group",
            span { class: "discard-ask-question", {move || question.get()} }
            button { class: "social-btn", onclick: on_keep, {move || keep.get()} }
            button { class: "social-btn danger", onclick: on_discard, {move || discard.get()} }
        }
    }
}

pub const CSS: &str = r#"
.discard-ask { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; font-size: 13px; color: var(--ink-2); }
"#;
