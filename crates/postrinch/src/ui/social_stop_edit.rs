//! What Cancel asks while a sent message is being edited and was changed
//! (`Composer::cancel_edit`): the calendar's "Leave the event unfinished?"
//! dialog (ui/leave_event.rs), the change dropped on the left and Keep
//! editing, which loses nothing, on the right. Escape or a click outside
//! keeps editing.

use rinch::prelude::*;

use crate::social_compose::Composer;

/// Over the window's other dialogs (rinch's default is 200), as the
/// calendar's question is; under the quit question's 300.
const OVER_DIALOGS: i32 = 250;

/// Mounted only while it asks: Escape goes to the dialog mounted last.
#[component]
pub fn social_stop_edit(composer: Composer) -> NodeHandle {
    let stay = move || composer.keep_editing();
    let drop_it = move || composer.clear();
    // The div only holds the `if`, which mounts the dialog while it asks.
    rsx! {
        div { class: "stop-edit-question",
        if composer.stopping.get() {
        Modal {
            opened: true,
            z_index: OVER_DIALOGS,
            onclose: stay,
            title: "",
            size: "lg",
            div { class: "dialog",
                h2 { class: "dialog-title", "Stop editing your message?" }
                p { class: "dialog-hint", "What you changed has not been saved. The message stays as it was sent." }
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
    use crate::social_stream::MessageAt;

    fn at() -> MessageAt {
        MessageAt {
            account: "ada@example.com".into(),
            place: "https://example.com/c/general".into(),
            id: "m1".into(),
        }
    }

    /// Up only while asking; Keep editing at the right, inside the dialog;
    /// Discard changes stops editing, Keep editing keeps the change.
    #[test]
    fn it_asks_only_for_a_changed_edit_and_keep_editing_is_rightmost() {
        let composer = Composer::new(Signal::new(Vec::new()));
        let mut app = TestApp::builder(move |__scope| {
            rsx! { div { style { {crate::ui::style::CSS} } {social_stop_edit(__scope, composer)} } }
        })
        .theme(rinch::ThemeProviderProps::default())
        .size(1000, 700)
        .mount();
        composer.begin_edit(at(), "sent".into(), Vec::new());
        composer.cancel_edit();
        app.settle();
        assert!(composer.editing.get().is_none(), "unchanged: stops at once");
        assert!(app.query_all(".dialog").is_empty());

        composer.begin_edit(at(), "sent".into(), Vec::new());
        composer.typed("sent, and more".into());
        composer.cancel_edit();
        app.settle();
        let dialog = app.bounds(".dialog");
        let buttons = app.query_all(".dialog-actions button");
        assert_eq!(buttons.len(), 2);
        let (discard, keep) = (app.bounds(&buttons[0]), app.bounds(&buttons[1]));
        assert!(keep.x > discard.x, "the button that keeps is on the right");
        for b in [discard, keep] {
            assert!(b.x >= dialog.x && b.x + b.width <= dialog.x + dialog.width);
        }
        composer.keep_editing();
        app.settle();
        assert!(app.query_all(".dialog").is_empty());
        assert_eq!(composer.text.get(), "sent, and more");
        assert!(composer.editing.get().is_some());

        composer.cancel_edit();
        app.settle();
        assert_eq!(app.query_all(".dialog").len(), 1);
        composer.clear();
        app.settle();
        assert!(app.query_all(".dialog").is_empty());
        assert!(composer.editing.get().is_none());
    }
}
