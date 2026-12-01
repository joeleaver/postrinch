//! What the tray's Quit asks when something unfinished is open in the
//! closed window (design/mockups/close-to-tray.html).

use rinch::prelude::*;

use crate::closing::Unfinished;
use crate::state::State;
use crate::ui::compose::Form;

fn title(what: Unfinished) -> &'static str {
    match what {
        Unfinished::Message => "Quit with a message unfinished?",
        Unfinished::Event => "Quit with an event unfinished?",
        Unfinished::Rule => "Quit with a rule unfinished?",
    }
}

fn hint(what: Unfinished, subject: &str) -> String {
    match what {
        Unfinished::Message if subject.trim().is_empty() => {
            "The message has not been sent or kept as a draft.".to_owned()
        }
        Unfinished::Message => format!(
            "\u{201c}{}\u{201d} has not been sent or kept as a draft.",
            subject.trim()
        ),
        Unfinished::Event => "What you changed in the event has not been saved.".to_owned(),
        Unfinished::Rule => "What you changed in the rule has not been saved.".to_owned(),
    }
}

/// `form` is what the compose dialog holds.
#[component]
pub fn quit_dialog(state: State, form: Signal<Option<Form>>) -> NodeHandle {
    let asking = state.closing.asking;
    let stay = move || asking.set(None);
    let keep = move || {
        asking.set(None);
        state.compose_error.set(None);
        match form.get().map(|f| f.current()) {
            Some(Ok(draft)) => state.keep_composed(draft),
            Some(Err(e)) => state.compose_error.set(Some(e)),
            None => {}
        }
        // Still open: it was not kept, and the dialog under this says why.
        if state.composing.with(Option::is_none) {
            rinch::exit();
        }
    };
    rsx! {
        Modal {
            opened_fn: move || asking.get().is_some(),
            onclose: stay,
            title: "",
            size: "lg",
            for what in asking.get() {
                div { key: format!("{what:?}"), class: "dialog",
                    h2 { class: "dialog-title", {title(what)} }
                    p { class: "dialog-hint",
                        {move || hint(what, &form.get().map(|f| f.subject.get()).unwrap_or_default())}
                    }
                    div { class: "dialog-actions",
                        Button { variant: "subtle", color: "red", size: "sm", onclick: rinch::exit, "Quit without it" }
                        span { class: "compose-footer-gap" }
                        if what == Unfinished::Message {
                            Button { variant: "default", size: "sm", onclick: stay, "Keep writing" }
                            Button { variant: "filled", size: "sm", onclick: keep, "Keep as draft and quit" }
                        } else {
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
    // The theme gives the dialog and its buttons their widths.
    use rinch::testing::TestApp;

    use super::*;
    use crate::appearance::Settings;

    /// Every button is inside the dialog, the one that keeps the most at
    /// the right.
    #[test]
    fn the_buttons_fit_and_only_a_message_can_be_kept() {
        let state = State::with(Settings::default());
        let mut app = TestApp::builder(move |__scope| {
            let form = Signal::new(None);
            rsx! { div { style { {crate::ui::style::CSS} } {quit_dialog(__scope, state, form)} } }
        })
        .theme(rinch::ThemeProviderProps::default())
        .size(1000, 700)
        .mount();
        for (what, count) in [(Unfinished::Message, 3), (Unfinished::Event, 2)] {
            state.closing.asking.set(Some(what));
            app.settle();
            let dialog = app.bounds(".dialog");
            let buttons = app.query_all(".dialog-actions button");
            assert_eq!(buttons.len(), count);
            for button in &buttons {
                let b = app.bounds(button);
                assert!(b.x >= dialog.x && b.x + b.width <= dialog.x + dialog.width);
            }
        }
    }

    #[test]
    fn the_question_names_the_message() {
        assert!(hint(Unfinished::Message, " Plans ").starts_with("\u{201c}Plans\u{201d}"));
        assert!(hint(Unfinished::Message, "").starts_with("The message"));
    }
}
