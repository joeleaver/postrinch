//! "Move 12 conversations to the trash?", asked before trashing two or
//! more (design/mockups/multi-select.html). Trashing one does not ask.

use std::rc::Rc;

use postrinch_commands::ThreadAction;
use rinch::prelude::*;

use crate::state::State;
use crate::ui::ask::{Ask, ask};

/// What the question says of `rows` rows: messages, when mail is listed
/// one message at a time.
fn title(n: usize, messages: bool) -> String {
    let what = if messages {
        "messages"
    } else {
        "conversations"
    };
    format!("Move {n} {what} to the trash?")
}

#[component]
pub fn trash_ask(state: State) -> NodeHandle {
    let trashing = state.picking.trashing;
    ask(
        __scope,
        "trash-question",
        Ask {
            asking: Rc::new(move || trashing.with(Option::is_some)),
            title: Rc::new(move || {
                trashing.with(|t| {
                    t.as_ref()
                        .map(|rows| title(rows.len(), rows.iter().all(|r| r.2.is_some())))
                        .unwrap_or_default()
                })
            }),
            hint: Rc::new(|| "Undo takes them back, and the trash keeps them for 30 days.".into()),
            keep: "Cancel",
            act: Rc::new(|| "Move to trash".to_owned()),
            cancel: Rc::new(move || trashing.set(None)),
            confirm: Rc::new(move || {
                if let Some(rows) = trashing.get() {
                    trashing.set(None);
                    state.act_rows(rows, vec![ThreadAction::Trash], None);
                }
            }),
        },
    )
}

#[cfg(test)]
mod tests {
    use rinch::testing::TestApp;

    use super::*;
    use crate::picking_ui::tests::{listing, pick};

    #[test]
    fn the_question_counts_what_goes() {
        assert_eq!(title(12, false), "Move 12 conversations to the trash?");
        assert_eq!(title(3, true), "Move 3 messages to the trash?");
    }
    /// The question about trashing has the window: a shortcut pressed under it
    /// does not act on the batch behind it, and Escape answers the question
    /// alone, keeping the batch.
    #[test]
    fn the_trash_question_holds_the_keys() {
        let state = listing();
        let mut app = TestApp::builder(move |__scope| {
            let root = rsx! {
                div {
                    style { {crate::ui::style::CSS} }
                    {trash_ask(__scope, state)}
                }
            };
            crate::ui::keys::listen(root.clone(), state);
            root
        })
        .theme(rinch::ThemeProviderProps::default())
        .size(1000, 700)
        .mount();
        pick(state);
        state.picking.trashing.set(Some(state.picked()));
        app.settle();
        for key in ["e", "s", "j", "v"] {
            app.press_key(key);
            app.settle();
        }
        assert_eq!(state.picked().len(), 3, "nothing acted behind the question");
        assert!(state.selected.get().is_none(), "nothing was opened");
        assert!(!state.picking.moving.get(), "no menu opened behind it");
        app.press_key("Escape");
        app.settle();
        assert!(state.picking.trashing.with(Option::is_none));
        assert_eq!(state.picked().len(), 3, "the batch is kept");
    }
}
