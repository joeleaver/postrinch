//! Settings › General, after design/mockups/close-to-tray.html: what
//! closing the window does. Also the window's own word on it when the tray
//! went away while it was closed.

use rinch::prelude::*;

use crate::closing::OnClose;
use crate::state::State;

#[component]
pub fn general(state: State) -> NodeHandle {
    rsx! {
        main { class: "settings-main",
            h1 { class: "settings-heading", "General" }
            h2 { class: "settings-subheading", "When I close the window" }
            div { class: "choices",
                {choice(__scope, state, OnClose::Quit, "Quit Postrinch", "Nothing syncs or notifies until you open it again.")}
                {choice(__scope, state, OnClose::Tray, "Keep it running in the system tray", "Mail keeps arriving, notices show, and queued messages go out. Open it again from its tray icon. To quit, use File \u{203a} Quit or the icon\u{2019}s menu.")}
            }
            if no_tray(state) {
                div { class: "notice trouble tray-note",
                    {if cfg!(windows) {
                        "The tray icon could not be shown, so closing the window quits Postrinch."
                    } else {
                        "This desktop shows no system tray, so closing the window quits Postrinch. On GNOME, the AppIndicator extension adds one."
                    }}
                }
            }
        }
    }
}

fn no_tray(state: State) -> bool {
    state.closing.choice.get() == OnClose::Tray && !state.closing.tray_here.get()
}

#[component]
fn choice(state: State, which: OnClose, name: &'static str, about: &'static str) -> NodeHandle {
    rsx! {
        div {
            class: {move || if state.closing.choice.get() == which { "choice chosen" } else { "choice" }},
            onclick: move || state.set_on_close(which),
            span { class: "choice-name", {name} }
            span { class: "choice-about", {about} }
        }
    }
}

/// Why the window opened by itself; a click puts it away.
#[component]
pub fn came_back(state: State) -> NodeHandle {
    rsx! {
        div {
            if state.closing.came_back.get() {
                div {
                    class: "notice trouble tray-gone",
                    onclick: move || state.closing.came_back.set(false),
                    "The system tray went away, so Postrinch opened its window again. Closing it now quits."
                }
            }
        }
    }
}

pub const CSS: &str = r#"
.tray-note { max-width: 520px; }
.tray-gone { margin: 8px 12px; cursor: pointer; }
"#;

#[cfg(test)]
#[path = "general_settings_tests.rs"]
mod tests;
