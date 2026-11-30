//! "Join with a link…", after the Joining mockup: an invite link, the
//! provider it names before anything is sent, the account to join as, and
//! what its provider says when it refuses.

use rinch::prelude::*;

use crate::state::State;

#[component]
pub fn social_join_dialog(state: State) -> NodeHandle {
    let link = state.social.join.link;
    rsx! {
        Modal {
            opened_fn: move || link.open.get(),
            onclose: move || link.close(),
            title: "",
            size: "md",
            div { class: "add-dialog",
                if link.open.get() {
                    {body(__scope, state)}
                }
            }
        }
    }
}

#[component]
fn body(state: State) -> NodeHandle {
    let link = state.social.join.link;
    // Where the link leads, once it is one.
    let provider = Memo::new(move || link.invite().map(|i| i.provider()));
    let found = Memo::new(move || {
        provider
            .get()
            .filter(|_| link.trouble.with(Option::is_none))
    });
    let not_one =
        Memo::new(move || provider.get().is_none() && link.text.with(|t| !t.trim().is_empty()));
    let can_join =
        Memo::new(move || provider.get().is_some() && link.account.with(|a| !a.is_empty()));
    let accounts: Vec<SelectOption> = state
        .social
        .join
        .accounts
        .get()
        .into_iter()
        .map(|a| SelectOption::new(a.clone(), a))
        .collect();
    rsx! {
        div { class: "dialog",
            h2 { class: "dialog-title", "Join with a link" }
            div { class: "add-field",
                span { class: "add-label", "Invite link" }
                TextInput {
                    spellcheck: false,
                    size: "sm",
                    placeholder: "https://provider/invite/\u{2026}",
                    value_fn: move || link.text.get(),
                    oninput: move |v: String| link.typed(v),
                    onsubmit: move || state.join_by_link(),
                }
            }
            p {
                class: "dialog-hint",
                style: {move || if not_one.get() { "" } else { "display: none" }},
                "This is not an invite link. One looks like https://provider/invite/\u{2026}"
            }
            // Keyed loops, not `if let` (rinch#2105).
            for provider in found.get() {
                div { key: provider.clone(), class: "sjoin-found",
                    span { class: "sdir-square sjoin-unknown", aria-hidden: "true", "?" }
                    div {
                        b { {format!("An invite to a group on {provider}")} }
                        p { class: "dialog-hint",
                            {format!("Joining tells {provider} who you are. The group\u{2019}s name shows once you are in.")}
                        }
                    }
                }
            }
            for why in link.trouble.get() {
                div { key: why.clone(), class: "sjoin-trouble", role: "alert", {why.clone()} }
            }
            div { class: "add-field",
                span { class: "add-label", "Join as" }
                Select {
                    size: "sm",
                    data: accounts,
                    placeholder: "Add an account in Settings first",
                    value_fn: move || link.account.get(),
                    onchange: move |v: String| link.account.set(v),
                }
            }
            div { class: "dialog-actions",
                Button { variant: "default", size: "sm", onclick: move || link.close(),
                    {|| if link.busy.get() { "Close" } else { "Cancel" }}
                }
                Button {
                    variant: "filled",
                    size: "sm",
                    disabled: {|| !can_join.get()},
                    loading: {|| link.busy.get()},
                    onclick: move || state.join_by_link(),
                    "Join"
                }
            }
        }
    }
}

pub const CSS: &str = r#"
.sjoin-found { display: flex; align-items: center; gap: 10px; padding: 10px 12px; border: 1px solid var(--line); border-radius: 8px; }
.sjoin-unknown { background: var(--faint); }
.sjoin-trouble {
    padding: 8px 12px; border: 1px solid var(--warn-line); border-radius: 8px;
    background: var(--warn-bg); color: var(--trouble); font-size: 12.5px; overflow-wrap: anywhere;
}
"#;
