//! The question asked before something that can't be taken back: the
//! account-removal and message-deletion dialog, its title and what goes,
//! then the button that keeps on the left and the red one that acts,
//! rightmost. Deleting an event, a rule or an agent's proposed rule, and
//! stopping a calendar's sharing or removing a shared calendar ask with it.

use std::rc::Rc;

use rinch::prelude::*;

/// What one question says and does. Its texts are read while it shows.
#[derive(Clone)]
pub(crate) struct Ask {
    /// Whether it is asking: it is mounted only then, so that Escape goes
    /// to it and not to a dialog under it.
    pub asking: Rc<dyn Fn() -> bool>,
    pub title: Rc<dyn Fn() -> String>,
    pub hint: Rc<dyn Fn() -> String>,
    /// The button that keeps things as they are, and what it says.
    pub keep: &'static str,
    /// The red button's words.
    pub act: Rc<dyn Fn() -> String>,
    /// The keeping button, Escape, × and the backdrop.
    pub cancel: Rc<dyn Fn()>,
    pub confirm: Rc<dyn Fn()>,
}

/// Over the window's other dialogs (rinch's default is 200), as the rule
/// editor asks from inside its own; under the quit question's 300.
const OVER_DIALOGS: i32 = 250;

/// The question, in a `div` of class `class` for finding it.
pub(crate) fn ask(__scope: &mut RenderScope, class: &'static str, ask: Ask) -> NodeHandle {
    let Ask {
        asking,
        title,
        hint,
        keep,
        act,
        cancel,
        confirm,
    } = ask;
    let showing = move || asking();
    rsx! {
        div { class: {class},
        if showing() {
        Modal {
            opened: true,
            z_index: OVER_DIALOGS,
            onclose: {let cancel = cancel.clone(); move || cancel()},
            title: "",
            size: "sm",
            div { class: "dialog",
                h2 { class: "dialog-title", {title()} }
                p { class: "dialog-hint", {hint()} }
                div { class: "dialog-actions",
                    Button { variant: "default", size: "sm", onclick: {let cancel = cancel.clone(); move || cancel()}, {keep} }
                    Button { variant: "filled", color: "red", size: "sm", onclick: {let confirm = confirm.clone(); move || confirm()}, {act()} }
                }
            }
        }
        }
        }
    }
}
