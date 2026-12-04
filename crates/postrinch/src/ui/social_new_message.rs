//! Starting a private conversation, in the conversation's place, after the
//! Social mockup's "Messages: new": From where there are several accounts,
//! To, the people offered, and Cancel and Start.

use postrinch_model::name_for_window;
use rinch::prelude::*;

use crate::social_add_flow::shown_actor;
use crate::social_new_message::Offer;
use crate::social_stream_shown::{face_color, initial};
use crate::state::State;

#[component]
pub fn social_new_message(state: State) -> NodeHandle {
    let ui = state.social.messages;
    let several = Memo::new(move || ui.accounts.with(|a| a.len() > 1));
    let offered = Memo::new(move || state.message_offers());
    let to = Memo::new(move || state.message_to());
    let field = rsx! {
        div { class: "snew-to",
            onkeydown: move |k: &KeyEventData| keys(state, k),
            TextInput {
                size: "sm",
                placeholder: "Name or address",
                spellcheck: false,
                value_fn: move || ui.to.get(),
                oninput: move |v: String| state.type_message_to(v),
                onsubmit: move || state.begin_message(),
            }
        }
    };
    if let Some(input) = field.query_selector("input") {
        input.focus();
    }
    let picker = rsx! {
        div { class: "snew",
            div { class: "social-head",
                div { class: "social-head-row", h2 { class: "social-title", span { class: "social-name", "New message" } } }
            }
            div { class: "snew-form",
                if several.get() {
                    div { class: "social-field", span { class: "social-label", "From" } {from(__scope, state)} }
                }
                div { class: "social-field", span { class: "social-label", "To" } {field.clone()} }
                for why in ui.trouble.get() {
                    div { key: why.clone(), class: "snew-trouble", role: "alert", {why.clone()} }
                }
                if !offered.get().is_empty() {
                    div { class: "snew-found", role: "listbox",
                        for offer in offered.get() {
                            div { key: format!("{}|{}|{:?}", offer.user, offer.name, offer.group),
                                {row(__scope, state, offer.clone(), to)}
                            }
                        }
                    }
                }
                div { class: "snew-hint", "Or type an address, such as @name@provider.example." }
                div { class: "snew-foot",
                    button { class: "social-btn", onclick: move || state.cancel_message(), "Cancel" }
                    button {
                        class: "social-btn filled",
                        disabled: {move || ui.busy.get() || to.get().is_none()},
                        onclick: move || state.begin_message(),
                        {move || if ui.busy.get() { "Starting\u{2026}" } else { "Start" }}
                    }
                }
            }
        }
    };
    // Escape cancels while the focus is in the picker, on Start's button
    // too, once it was clicked. It is a dismiss entry on the picker, so an
    // open From list, whose entry lies inside it, closes first. With the
    // focus elsewhere (a panel opened beside it), the key is the window's.
    let root = picker.clone();
    let escape = push_dismiss_handler_within(&picker, move || {
        let ours = ui.picking.get() && root.is_rendered() && holds_focus(&root);
        if ours {
            state.cancel_message();
        }
        ours
    });
    __scope.on_cleanup(move || drop(escape));
    picker
}

/// To's: the arrows go through those offered. Enter is the input's own.
fn keys(state: State, k: &KeyEventData) -> bool {
    if !k.is_down() {
        return false;
    }
    match k.key.as_str() {
        "ArrowDown" => state.mark_message_to(1),
        "ArrowUp" => state.mark_message_to(-1),
        _ => return false,
    }
    true
}

/// Whether the focus is on `root` or inside it.
fn holds_focus(root: &NodeHandle) -> bool {
    let target = root.node_id();
    std::iter::successors(root.active_element(), NodeHandle::parent_node)
        .any(|node| node.node_id() == target)
}

/// Which account it is from.
#[component]
fn from(state: State) -> NodeHandle {
    let ui = state.social.messages;
    let data: Vec<SelectOption> = untracked_accounts(state)
        .into_iter()
        .map(|actor| SelectOption::new(actor.clone(), shown_actor(&actor)))
        .collect();
    rsx! {
        Select {
            data: data,
            value_fn: move || ui.from.get(),
            onchange: move |v: String| state.message_from(v),
        }
    }
}

fn untracked_accounts(state: State) -> Vec<String> {
    rinch::untracked(|| {
        let accounts = state.social.messages.accounts;
        accounts.with(|a| a.iter().map(|a| a.actor.clone()).collect())
    })
}

/// Someone offered. A click puts their address in To.
#[component]
fn row(state: State, offer: Offer, to: Memo<Option<String>>) -> NodeHandle {
    let Offer { user, name, group } = offer;
    let style = format!("background: {}", face_color(&user));
    let letter = initial(&name);
    let address = shown_actor(&user);
    let title = user.clone();
    let mut under = name_for_window(&address);
    if let Some(group) = group {
        under += &format!(" \u{b7} in {}", name_for_window(&group));
    }
    let name = name_for_window(&name);
    let on = {
        let user = user.clone();
        Memo::new(move || to.get().is_some_and(|to| to.eq_ignore_ascii_case(&user)))
    };
    rsx! {
        div {
            class: {move || if on.get() { "snew-row on" } else { "snew-row" }},
            role: "option",
            aria-selected: {move || if on.get() { "true" } else { "false" }},
            title: title,
            onclick: move || state.type_message_to(address.clone()),
            span { class: "smsg-av", style: style, {letter} }
            b { {name} }
            span { class: "snew-address", {under} }
        }
    }
}

pub const CSS: &str = r#"
.snew { flex: 1; min-height: 0; overflow-y: auto; }
.snew-form { max-width: 560px; padding: 22px 24px; display: flex; flex-direction: column; gap: 12px; }
.snew-to { display: block; }
.snew-trouble { color: var(--trouble); font-size: 13px; }
.snew-found { border: 1px solid var(--line); border-radius: 8px; overflow: hidden; }
.snew-found > div + div { border-top: 1px solid var(--line-soft); }
.snew-row { display: flex; align-items: center; gap: 10px; padding: 8px 12px; cursor: pointer; }
.snew-row b { flex: none; max-width: 50%; font-size: 13px; white-space: nowrap; overflow: hidden; }
.snew-row:hover { background: var(--row-hover); }
.snew-row.on { background: var(--accent-tint); }
.snew-address { flex: 1; min-width: 0; color: var(--faint); font-size: 12px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
.snew-hint { font-size: 12.5px; color: var(--muted); }
.snew-foot { display: flex; justify-content: flex-end; gap: 8px; }
"#;

#[cfg(test)]
mod tests {
    use postrinch_store::SocialAccountState::Active;
    use rinch::testing::TestApp;

    use super::*;
    use crate::social_messages::tests::{ADA, BOB, messages};
    use crate::social_new_message::tests::account;

    /// Escape cancels the picker with the focus on Start, once Start was
    /// clicked and it could not start (here, with no engine).
    #[test]
    fn escape_cancels_after_start_was_clicked() {
        let state = messages();
        let ui = state.social.messages;
        ui.accounts.set(vec![account(ADA, Active)]);
        state.start_message();
        let mut app = TestApp::builder(move |__scope| {
            rsx! { div { {social_new_message(__scope, state)} } }
        })
        .size(800, 500)
        .mount();
        state.type_message_to("@mira@far.example".into());
        app.settle();
        app.click_on(".snew-foot .social-btn.filled");
        app.settle();
        assert!(ui.picking.get(), "still picking");
        app.press_key("Escape");
        app.settle();
        assert!(!ui.picking.get(), "Escape cancelled it");
    }

    /// Escape with From's list open closes the list, not the picker; the
    /// next Escape cancels it.
    #[test]
    fn escape_closes_from_first() {
        let state = messages();
        let ui = state.social.messages;
        ui.accounts
            .set(vec![account(ADA, Active), account(BOB, Active)]);
        state.start_message();
        let mut app = TestApp::builder(move |__scope| {
            rsx! { div { {social_new_message(__scope, state)} } }
        })
        .size(800, 500)
        .mount();
        state.type_message_to("mira".into());
        app.settle();
        let from = ".rinch-select__input";
        app.click_on(from);
        app.settle();
        assert_eq!(
            app.attribute(from, "aria-expanded").as_deref(),
            Some("true")
        );
        app.press_key("Escape");
        app.settle();
        assert_eq!(
            app.attribute(from, "aria-expanded").as_deref(),
            Some("false")
        );
        assert!(ui.picking.get(), "still picking");
        assert_eq!(ui.to.get(), "mira", "To kept");
        app.press_key("Escape");
        app.settle();
        assert!(!ui.picking.get(), "the second Escape cancelled it");
    }

    /// With the picker laid out of sight, To focused still, Escape is not
    /// the picker's.
    #[test]
    fn escape_leaves_a_picker_out_of_sight() {
        let state = messages();
        let ui = state.social.messages;
        ui.accounts.set(vec![account(ADA, Active)]);
        state.start_message();
        let hidden = Signal::new(false);
        let mut app = TestApp::builder(move |__scope| {
            rsx! { div {
                style: {move || if hidden.get() { "display: none" } else { "" }},
                {social_new_message(__scope, state)}
            } }
        })
        .size(800, 500)
        .mount();
        app.settle();
        hidden.set(true);
        app.settle();
        app.press_key("Escape");
        app.settle();
        assert!(ui.picking.get(), "still picking");
        hidden.set(false);
        app.settle();
        app.press_key("Escape");
        app.settle();
        assert!(!ui.picking.get(), "shown again, Escape cancels it");
    }

    /// With the focus outside the picker (a panel's ✎ beside it), Escape
    /// is the window's: the picker stays.
    #[test]
    fn escape_elsewhere_leaves_it() {
        let state = messages();
        let ui = state.social.messages;
        ui.accounts.set(vec![account(ADA, Active)]);
        state.start_message();
        let mut app = TestApp::builder(move |__scope| {
            rsx! { div {
                button { class: "outside", "✎" }
                {social_new_message(__scope, state)}
            } }
        })
        .size(800, 500)
        .mount();
        app.settle();
        app.click_on(".outside");
        app.settle();
        app.press_key("Escape");
        app.settle();
        assert!(ui.picking.get(), "still picking");
    }
}
