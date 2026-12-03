//! The dialog that adds an OFSCP account and signs one in again
//! (design/mockups/ofscp-add-account.html, steps 2–4, "Clock is off",
//! "Make an account" and "Sign in again"). The chooser's tile that opens
//! it is in `add_account_choose`; the state and the engine's work are in
//! `social_add`.

use postrinch_social::SignInStep;
use rinch::prelude::*;

use crate::social_add::SocialAddUi;
use crate::social_add_flow::{Provider, SocialStep, domain_of, shown_actor};
use crate::state::State;
use crate::ui::add_account::head;

/// The provider the "Make an account" step offers first: the reference
/// provider.
const REFERENCE_PROVIDER: &str = "forumall.app";

#[component]
pub fn social_add_dialog(state: State) -> NodeHandle {
    let ui = state.social.accounts.add;
    rsx! {
        Modal {
            opened_fn: move || ui.step.get().is_some(),
            onclose: move || ui.close(),
            title: "",
            size: "md",
            div { class: "add-dialog",
                match ui.step.get() {
                    Some(SocialStep::Handle) => {handle(__scope, ui)},
                    Some(SocialStep::Found) => {found(__scope, state)},
                    Some(SocialStep::Signing) => {signing(__scope, ui)},
                    Some(SocialStep::Skew) => {skew(__scope, state)},
                    Some(SocialStep::Create) => {create(__scope, ui)},
                    Some(SocialStep::Again) => {again(__scope, state)},
                    None => "",
                }
            }
        }
    }
}

/// What went wrong, on the step the person is back on.
fn error_line(__scope: &mut RenderScope, ui: SocialAddUi) -> NodeHandle {
    rsx! {
        div {
            for error in ui.error.get() {
                p { key: error.clone(), class: "add-error", {error.clone()} }
            }
        }
    }
}

/// The handle being added, as the steps after the handle show it.
fn adding(ui: SocialAddUi) -> String {
    ui.found
        .get()
        .map(|found| shown_actor(&found.actor.to_string()))
        .unwrap_or_default()
}

#[component]
fn handle(ui: SocialAddUi) -> NodeHandle {
    rsx! {
        div { class: "dialog",
            {head(__scope, "Groups and messages".into(), "Sign in with the account you already have.".into())}
            div { class: "add-field",
                span { class: "add-label", "Handle" }
                TextInput {
                    spellcheck: false,
                    size: "sm",
                    placeholder: "you@provider",
                    value_fn: move || ui.handle.get(),
                    oninput: move |v: String| ui.handle.set(v),
                    onsubmit: move || ui.look_up(),
                }
            }
            p { class: "dialog-hint",
                "No account yet? "
                span { class: "add-link", onclick: move || ui.go(SocialStep::Create), "Make one on a provider…" }
            }
            {error_line(__scope, ui)}
            div { class: "dialog-actions",
                span { class: "add-spacer" }
                Button { variant: "default", size: "sm", onclick: move || ui.close(), "Cancel" }
                Button {
                    variant: "filled",
                    size: "sm",
                    loading: {|| ui.busy.get()},
                    onclick: move || ui.look_up(),
                    "Continue"
                }
            }
        }
    }
}

#[component]
fn found(state: State) -> NodeHandle {
    let ui = state.social.accounts.add;
    let Some(provider) = ui.found.get().map(|found| Provider::of(&found)) else {
        return rsx! { div {} };
    };
    let version = format!("OFSCP {}", provider.version);
    let addresses = provider.addresses();
    rsx! {
        div { class: "dialog",
            {head(__scope, "Groups and messages".into(), adding(ui))}
            div { class: "add-found",
                div { class: "add-row",
                    span { class: "add-who", {postrinch_model::name_for_window(&provider.name)} }
                    span { class: "add-spacer" }
                    span { class: "social-ok", {version} }
                }
                div { class: "add-server", {addresses} }
                div { class: "settings-hint",
                    "Private messages, follows, read markers and notifications are offered here."
                }
            }
            div { class: "add-field",
                span { class: "add-label", "Password" }
                PasswordInput {
                    size: "sm",
                    autocomplete: "off",
                    value_fn: move || ui.password.get(),
                    oninput: move |v: String| ui.password.set(v),
                    onsubmit: move || ui.sign_in(state),
                }
            }
            {error_line(__scope, ui)}
            div { class: "dialog-actions",
                span { class: "add-spacer" }
                Button { variant: "default", size: "sm", onclick: move || ui.go(SocialStep::Handle), "Back" }
                Button { variant: "filled", size: "sm", onclick: move || ui.sign_in(state), "Sign in" }
            }
        }
    }
}

#[component]
fn signing(ui: SocialAddUi) -> NodeHandle {
    let domain = ui
        .found
        .get()
        .map(|found| domain_of(&found.actor.to_string()).to_owned())
        .unwrap_or_default();
    let device = crate::actions::sync()
        .map(|sync| sync.social.device_name().to_owned())
        .unwrap_or_default();
    let signed_in = format!("Signed in to {domain}");
    let keyed = format!("Made a key for this computer and registered it as “{device}”");
    // Read where each is used, so that each step shows as it passes.
    let password = move || ui.passed.get() >= Some(SignInStep::PasswordTaken);
    let key = move || ui.passed.get() >= Some(SignInStep::KeyRegistered);
    rsx! {
        div { class: "dialog",
            {head(__scope, "Groups and messages".into(), adding(ui))}
            div { class: "social-steps",
                if password() {
                    div { class: "social-step",
                        span { class: "social-mark social-ok", "✓" }
                        span { {signed_in.clone()} }
                    }
                } else {
                    div { class: "social-step",
                        span { class: "social-mark", span { class: "social-spin" } }
                        span { {format!("Signing in to {domain}…")} }
                    }
                }
                if key() {
                    div { class: "social-step",
                        span { class: "social-mark social-ok", "✓" }
                        span { {keyed.clone()} }
                    }
                    div { class: "social-step",
                        span { class: "social-mark", span { class: "social-spin" } }
                        span { "Finding your groups, follows and messages…" }
                    }
                } else if password() {
                    div { class: "social-step",
                        span { class: "social-mark", span { class: "social-spin" } }
                        span { "Making a key for this computer…" }
                    }
                }
            }
        }
    }
}

#[component]
fn skew(state: State) -> NodeHandle {
    let ui = state.social.accounts.add;
    let who = match ui.again.get() {
        Some(actor) if ui.skew_back.get() == SocialStep::Again => shown_actor(&actor),
        _ => adding(ui),
    };
    rsx! {
        div { class: "dialog",
            {head(__scope, "Groups and messages".into(), who)}
            div { class: "add-warn", {|| ui.skew.get()} }
            div { class: "dialog-actions",
                span { class: "add-spacer" }
                Button { variant: "default", size: "sm", onclick: move || back_from_skew(ui), "Back" }
                Button { variant: "filled", size: "sm", onclick: move || ui.try_again(), "Try again" }
            }
        }
    }
}

/// Back on the clock step: to the handle when adding, out when signing in
/// again.
fn back_from_skew(ui: SocialAddUi) {
    match ui.skew_back.get() {
        SocialStep::Again => ui.close(),
        _ => ui.go(SocialStep::Handle),
    }
}

#[component]
fn create(ui: SocialAddUi) -> NodeHandle {
    rsx! {
        div { class: "dialog",
            {head(
                __scope,
                "Make an account".into(),
                "OFSCP accounts live on a provider you choose. Any of them can talk to all the others.".into(),
            )}
            div { class: "add-choice", onclick: move || ui.open_sign_up(REFERENCE_PROVIDER),
                span { class: "add-choice-icon", "◎" }
                div {
                    span { class: "add-choice-name", {REFERENCE_PROVIDER} }
                    span { class: "add-choice-about", "The reference provider. Opens its sign-up page in your browser." }
                }
            }
            div { class: "add-field",
                span { class: "add-label", "Or another provider" }
                TextInput {
                    spellcheck: false,
                    size: "sm",
                    placeholder: "provider address, such as social.example.com",
                    value_fn: move || ui.other.get(),
                    oninput: move |v: String| ui.other.set(v),
                    onsubmit: move || ui.open_sign_up(&ui.other.get()),
                }
            }
            p { class: "dialog-hint", "Come back here with your new handle once it's made." }
            {error_line(__scope, ui)}
            div { class: "dialog-actions",
                span { class: "add-spacer" }
                Button { variant: "default", size: "sm", onclick: move || ui.go(SocialStep::Handle), "Back" }
            }
        }
    }
}

#[component]
fn again(state: State) -> NodeHandle {
    let ui = state.social.accounts.add;
    let who = ui.again.get().map(|a| shown_actor(&a)).unwrap_or_default();
    rsx! {
        div { class: "dialog",
            {head(__scope, "Sign in again".into(), who)}
            div { class: "add-field",
                span { class: "add-label", "Password" }
                PasswordInput {
                    size: "sm",
                    autocomplete: "off",
                    value_fn: move || ui.password.get(),
                    oninput: move |v: String| ui.password.set(v),
                    onsubmit: move || ui.sign_in_again(state),
                }
            }
            {error_line(__scope, ui)}
            div { class: "dialog-actions",
                span { class: "add-spacer" }
                Button { variant: "default", size: "sm", onclick: move || ui.close(), "Cancel" }
                Button {
                    variant: "filled",
                    size: "sm",
                    loading: {|| ui.busy.get()},
                    onclick: move || ui.sign_in_again(state),
                    "Sign in"
                }
            }
        }
    }
}

pub const CSS: &str = r#"
.social-ok { color: var(--green-ink); }
.social-steps { display: flex; flex-direction: column; gap: 6px; font-size: 13px; }
.social-step { display: flex; gap: 8px; align-items: center; }
.social-mark { width: 16px; display: flex; justify-content: center; }
.social-spin { display: inline-block; width: 12px; height: 12px; border: 2px solid var(--line); border-top-color: var(--accent); border-radius: 50%; animation: social-spin .8s linear infinite; }
@keyframes social-spin { to { transform: rotate(360deg); } }
"#;
