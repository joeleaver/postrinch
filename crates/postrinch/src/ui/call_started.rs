//! The card of a call someone started, after the calls mockup's "Call
//! started" (`design/mockups/ofscp-calls.html`): where the call card sits,
//! at the sidebar's foot in every mode, their face, "Mira started a call"
//! and the call's channel and group; under them Not now, then Join, the
//! confirming one, at the right. Which call it shows, and what its
//! buttons do, is `call_started.rs`'.

use postrinch_commands::CallStarted;
use rinch::prelude::*;

use crate::call_started::{card, join, line, not_now, who};
use crate::social_stream_shown::initial;
use crate::state::State;
use crate::ui::social_face::face;

/// The card, while a call started is to be told of.
#[component]
pub fn call_started(state: State) -> NodeHandle {
    let shown = Memo::new(move || card(state));
    rsx! {
        div {
            class: "ccard-at",
            style: {move || if shown.get().is_some() { "" } else { "display: none" }},
            // Built anew for each call: what it shows is of that call.
            for call in shown.get() {
                div { key: call.key(), {started(__scope, state, call.clone())} }
            }
        }
    }
}

fn started(__scope: &mut RenderScope, state: State, call: CallStarted) -> NodeHandle {
    let said = line(&call);
    let by = call.started_by.clone();
    let (named, later, now) = (call.clone(), call.clone(), call);
    rsx! {
        div { class: "ccard ccard-ring", role: "group", aria-label: "A call started",
            div { class: "cstart-top",
                {face(__scope, state, &by, initial(&by), "cstart-av")}
                div {
                    // Their name as it comes to be known, the handle until then.
                    b { class: "cstart-title", {|| format!("{} started a call", who(state, &named))} }
                    small { class: "ccard-line cstart-line", {said} }
                }
            }
            div { class: "cstart-acts",
                button { class: "cstart-btn", onclick: move || not_now(state, &later), "Not now" }
                button { class: "cstart-btn answer", onclick: move || join(state, &now), "Join" }
            }
        }
    }
}

pub const CSS: &str = r#"
.ccard-ring { border-color: var(--live); box-shadow: 0 0 0 3px color-mix(in srgb, var(--live) 25%, transparent); }
.cstart-top { display: flex; align-items: center; gap: 8px; }
.cstart-top div { flex: 1; min-width: 0; font-size: 12.5px; line-height: 1.3; }
.cstart-av { width: 34px; height: 34px; border-radius: 50%; flex-shrink: 0; color: #fff; font-weight: 700; font-size: 13px; display: flex; align-items: center; justify-content: center; overflow: hidden; }
.cstart-title { display: block; font-size: 13px; color: var(--ink); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
.cstart-acts { display: flex; gap: 6px; }
.cstart-btn { flex: 1; min-width: 0; height: 30px; padding: 0; display: flex; align-items: center; justify-content: center; border-radius: 6px; border: 1px solid var(--field); background: var(--surface); color: var(--ink-2); font: inherit; font-size: 13px; cursor: pointer; }
.cstart-btn.answer { background: var(--live); border-color: var(--live); color: #fff; font-weight: 600; }
"#;

#[cfg(test)]
#[path = "call_started_visual_tests.rs"]
mod visual_tests;
