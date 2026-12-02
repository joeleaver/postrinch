//! What leaving a changed event asks (`calendar_leave.rs`): the quit
//! question's dialog, the change dropped on the left and Keep editing,
//! which loses nothing, on the right.

use rinch::prelude::*;

use crate::state::State;

/// Over the window's other dialogs (rinch's default is 200), as a
/// reminder or an agent can ask while one is open; under the quit
/// question's 300.
const OVER_DIALOGS: i32 = 250;

/// Mounted only while it asks, as the quit question is: Escape goes to the
/// dialog mounted last.
#[component]
pub fn leave_event(state: State) -> NodeHandle {
    let stay = move || state.keep_editing();
    let drop_it = move || state.drop_edit();
    rsx! {
        div { class: "leave-event-question",
        if state.calendar.leaving.with(Option::is_some) {
        Modal {
            opened: true,
            z_index: OVER_DIALOGS,
            onclose: stay,
            title: "",
            size: "lg",
            div { class: "dialog",
                h2 { class: "dialog-title", "Leave the event unfinished?" }
                p { class: "dialog-hint", "What you changed in the event has not been saved." }
                div { class: "dialog-actions",
                    Button { variant: "subtle", color: "red", size: "sm", onclick: drop_it, "Discard changes" }
                    span { class: "compose-footer-gap" }
                    Button { variant: "filled", size: "sm", onclick: stay, "Keep editing" }
                }
            }
        }
        }
        }
    }
}

#[cfg(test)]
mod tests {
    use rinch::testing::TestApp;

    use super::*;
    use crate::appearance::Settings;
    use crate::calendar_leave::Leave;

    /// Up only while asking; Keep editing at the right, inside the dialog.
    #[test]
    fn it_asks_only_while_leaving_and_keep_editing_is_rightmost() {
        let state = State::with(Settings::default());
        let mut app = TestApp::builder(move |__scope| {
            rsx! { div { style { {crate::ui::style::CSS} } {leave_event(__scope, state)} } }
        })
        .theme(rinch::ThemeProviderProps::default())
        .size(1000, 700)
        .mount();
        assert!(app.query_all(".dialog").is_empty());
        state.calendar.leaving.set(Some(Leave::Open(None)));
        app.settle();
        let dialog = app.bounds(".dialog");
        let buttons = app.query_all(".dialog-actions button");
        assert_eq!(buttons.len(), 2);
        let (discard, keep) = (app.bounds(&buttons[0]), app.bounds(&buttons[1]));
        assert!(keep.x > discard.x, "the button that keeps is on the right");
        for b in [discard, keep] {
            assert!(b.x >= dialog.x && b.x + b.width <= dialog.x + dialog.width);
        }
        state.keep_editing();
        app.settle();
        assert!(app.query_all(".dialog").is_empty());
    }
}
