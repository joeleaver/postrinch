//! What quitting asks when something unfinished is open: the tray's Quit,
//! and closing the window while the tray that was chosen is away
//! (design/mockups/close-to-tray.html).

use rinch::prelude::*;
use rinch::untracked;

use crate::closing::Unfinished;
use crate::state::State;
use crate::ui::compose::Form;

fn title(what: Unfinished) -> &'static str {
    match what {
        Unfinished::Message => "Quit with a message unfinished?",
        Unfinished::Social => "Quit with a message unfinished?",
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
        Unfinished::Social => "What you wrote in Social has not been sent.".to_owned(),
        Unfinished::Event => "What you changed in the event has not been saved.".to_owned(),
        Unfinished::Rule => "What you changed in the rule has not been saved.".to_owned(),
    }
}

/// Over every other dialog: what it asks about may be open in one.
const ABOVE: i32 = 300;

/// `form` is what the compose dialog holds. The dialog is mounted only
/// while it asks: Escape goes to the dialog mounted last, which a dialog
/// of a page opened since the window did would otherwise be.
#[component]
pub fn quit_dialog(state: State, form: Signal<Option<Form>>) -> NodeHandle {
    let asking = state.closing.asking;
    let stay = move || asking.set(None);
    // Only while the message is open: once it closes, its fields are gone.
    let written = move || {
        if state.composing.with(Option::is_none) {
            return None;
        }
        untracked(|| form.get())
    };
    let keep = move || {
        let written = written().map(|f| f.current());
        asking.set(None);
        state.compose_error.set(None);
        match written {
            Some(Ok(draft)) => state.keep_composed(draft),
            Some(Err(e)) => state.compose_error.set(Some(e)),
            None => {}
        }
        // Still open: it was not kept, and the dialog under this says why.
        if state.composing.with(Option::is_none) {
            state.ask_then_quit(Some(Unfinished::Message));
        }
    };
    let without = move || {
        let past = asking.get();
        asking.set(None);
        state.ask_then_quit(past);
    };
    rsx! {
        div { class: "quit-question",
        if asking.get().is_some() {
        Modal {
            opened: true,
            z_index: ABOVE,
            onclose: stay,
            title: "",
            size: "lg",
            for what in asking.get() {
                div { key: format!("{what:?}"), class: "dialog",
                    h2 { class: "dialog-title", {title(what)} }
                    p { class: "dialog-hint",
                        {move || {
                            let form = if what == Unfinished::Message { written() } else { None };
                            hint(what, &form.map(|f| f.subject.get()).unwrap_or_default())
                        }}
                    }
                    div { class: "dialog-actions",
                        Button { variant: "subtle", color: "red", size: "sm", onclick: without, "Quit without it" }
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
        for (what, count) in [
            (Unfinished::Message, 3),
            (Unfinished::Social, 2),
            (Unfinished::Event, 2),
        ] {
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

    /// The rule editor opened after the window did, as Settings does: the
    /// question is over it, and Escape answers the question alone.
    #[test]
    fn the_question_is_over_a_rule_being_edited() {
        let state = State::with(Settings::default());
        let page = Signal::new(false);
        let mut app = TestApp::builder(move |__scope| {
            let form = Signal::new(None);
            rsx! {
                div {
                    style { {crate::ui::style::CSS} }
                    div {
                        if page.get() {
                            {crate::ui::rule_editor::rule_editor(__scope, state)}
                        }
                    }
                    {quit_dialog(__scope, state, form)}
                }
            }
        })
        .theme(rinch::ThemeProviderProps::default())
        .size(1000, 700)
        .mount();
        page.set(true);
        state
            .rules
            .draft
            .set(Some(crate::rule_draft::Draft::default()));
        app.settle();
        state.closing.asking.set(Some(Unfinished::Rule));
        app.settle();
        app.press_key("Escape");
        app.settle();
        assert_eq!(state.closing.asking.get(), None);
        assert!(state.rules.draft.with(Option::is_some), "the rule is kept");

        // Asked again, its buttons are what a press reaches.
        state.closing.asking.set(Some(Unfinished::Rule));
        app.settle();
        app.click_on(".quit-question .dialog-actions button:last-child");
        app.settle();
        assert_eq!(state.closing.asking.get(), None);
        assert!(state.rules.draft.with(Option::is_some));
    }

    #[test]
    fn the_question_names_the_message() {
        assert!(hint(Unfinished::Message, " Plans ").starts_with("\u{201c}Plans\u{201d}"));
        assert!(hint(Unfinished::Message, "").starts_with("The message"));
    }

    /// A message was written and closed, and its fields freed with it:
    /// asking about an event after does not read them.
    #[test]
    fn a_message_closed_before_is_not_read() {
        let state = State::with(Settings::default());
        let mut app = TestApp::builder(move |__scope| {
            let form = Signal::new(None);
            rsx! {
                div {
                    {crate::ui::compose::compose_dialog(__scope, state, form)}
                    {quit_dialog(__scope, state, form)}
                }
            }
        })
        .theme(rinch::ThemeProviderProps::default())
        .size(1000, 700)
        .mount();
        let account = postrinch_model::EmailAddress::parse("ada@example.org").unwrap();
        state.composing.set(Some(crate::writing::Compose {
            draft: postrinch_model::Draft::new(account),
            proposal: None,
            title: String::new(),
            opening: 1,
        }));
        app.settle();
        state.composing.set(None);
        app.settle();
        for what in [Unfinished::Event, Unfinished::Message] {
            state.closing.asking.set(Some(what));
            app.settle();
            assert!(app.query(".dialog-hint").is_some());
        }
    }
}
