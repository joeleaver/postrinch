//! "Replying to Ada | Fixed in 0.4.2…  ✕" over a stream's composer, after
//! the reply-style mockup: the message what is being written answers,
//! chosen with ↩ in a stream that shows replies at their own time
//! (social_compose_reply.rs). ✕ stops replying.

use rinch::prelude::*;

use crate::social_compose::Composer;
use crate::ui::social_composer::Target;

/// The message a composer's reply answers, as the line names it.
#[derive(Debug, Clone, PartialEq)]
pub struct Replying {
    /// Its author, as the stream names them.
    pub author: String,
    /// How it begins, on one line.
    pub text: String,
}

#[component]
pub fn replying_line(composer: Composer, target: Memo<Option<Target>>) -> NodeHandle {
    let replying = Memo::new(move || {
        target
            .get()
            .and_then(|t| t.replying)
            .filter(|_| composer.editing.with(Option::is_none))
    });
    rsx! {
        div { class: "scomp-replying",
            style: {move || if replying.get().is_some() { "" } else { "display: none" }},
            "Replying to"
            b { {move || replying.get().map(|r| r.author).unwrap_or_default()} }
            span { class: "scomp-replying-text", {move || replying.get().map(|r| r.text).unwrap_or_default()} }
            button { class: "scomp-replying-stop", title: "Stop replying",
                onclick: move || composer.stop_replying(),
                "\u{2715}"
            }
        }
    }
}

pub const CSS: &str = r#"
.scomp-replying { display: flex; align-items: center; gap: 6px; min-width: 0; margin-bottom: 6px; font-size: 12.5px; color: var(--muted); white-space: nowrap; }
.scomp-replying b { color: var(--ink-2); font-weight: 600; }
.scomp-replying-text { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; border-left: 2px solid var(--accent); padding-left: 6px; color: var(--ink-2); }
.scomp-replying-stop { border: none; background: none; padding: 0 4px; font-size: 12px; color: var(--muted); cursor: pointer; }
.scomp-replying-stop:hover { color: var(--ink); }
"#;
