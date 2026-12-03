//! A social account in Settings › Accounts (design/mockups/ofscp-add-account.html,
//! "Added" and "Needs to sign in"): its row under the mail accounts, its
//! page, what is said once of them all, and the question before it is
//! signed out and removed. The state is `social_accounts`.

use postrinch_model::name_for_window;
use postrinch_store::SocialAccountState;
use rinch::prelude::*;

use crate::social_accounts::SocialAccountRow;
use crate::social_add_flow::{domain_of, shown_actor};
use crate::social_said::sentence;
use crate::state::State;

/// What OFSCP asks a client to make clear (§8.3), said once, here.
const NOT_ENCRYPTED: &str = "Private messages on social accounts aren't end-to-end encrypted: your provider and the other person's can read them.";

/// Each social account's row, after the mail accounts', and under them,
/// when there are any, who can read their private messages.
#[component]
pub fn social_rows(state: State) -> NodeHandle {
    let accounts = state.social.accounts;
    rsx! {
        div { class: "social-rows",
            for row in accounts.list.get() {
                div { key: format!("{}|{:?}", row.info.actor, row.info.state),
                    {social_row(__scope, state, row.clone())}
                }
            }
            if !accounts.list.get().is_empty() {
                p { class: "settings-hint", {NOT_ENCRYPTED} }
            }
        }
    }
}

#[component]
fn social_row(state: State, row: SocialAccountRow) -> NodeHandle {
    let accounts = state.social.accounts;
    let actor = row.info.actor.clone();
    let (chosen, clicked, connected) = (actor.clone(), actor.clone(), actor.clone());
    let account_state = row.info.state;
    rsx! {
        div {
            class: {|| {
                let here = accounts.shown.get().is_some_and(|s| s.eq_ignore_ascii_case(&chosen));
                if here { "account-row chosen" } else { "account-row" }
            }},
            onclick: move || {
                // The person moved on: what was said before (the account
                // just removed, say) no longer stands.
                state.notice.drop_said();
                accounts.shown.set(Some(clicked.clone()));
            },
            span { class: "dot social-dot" }
            div { class: "account-row-text",
                span { class: "account-address", {shown_actor(&actor)} }
                span {
                    class: if trouble(account_state) { "account-state trouble" } else { "account-state" },
                    {|| format!("OFSCP · {}", row_line(account_state, !accounts.connected_to(&connected).is_empty()))}
                }
            }
        }
    }
}

fn trouble(state: SocialAccountState) -> bool {
    state != SocialAccountState::Active
}

/// What a row says of the account's state.
pub fn row_line(state: SocialAccountState, connected: bool) -> &'static str {
    match state {
        SocialAccountState::Active if connected => "Connected",
        SocialAccountState::Active => "Not connected",
        SocialAccountState::NeedsSignIn => "Needs to sign in",
        SocialAccountState::ClockSkewed => "Clock is off",
    }
}

/// What the account's page says of its state, in full.
pub fn state_line(state: SocialAccountState, connected: bool, actor: &str) -> String {
    let domain = domain_of(actor);
    match state {
        SocialAccountState::NeedsSignIn => format!(
            "Needs to sign in: {domain} no longer accepts this computer’s key (it was signed out elsewhere, or the password was changed)"
        ),
        SocialAccountState::ClockSkewed => format!(
            "Clock is off: {domain}'s clock and this computer's differ by more than five minutes, so it refuses Postrinch's requests. Set this computer's clock to set itself, then sign in again."
        ),
        SocialAccountState::Active => row_line(state, connected).to_owned(),
    }
}

/// How a profile change on its way is going, when one is.
pub fn pending_line(row: &SocialAccountRow) -> Option<(String, bool)> {
    let pending = row.info.pending.as_ref()?;
    let domain = domain_of(&row.info.actor);
    Some(match (&pending.error, pending.refused) {
        (Some(error), true) => (
            format!("{domain} refused the profile change. {}", sentence(error)),
            true,
        ),
        (Some(error), false) => (
            format!(
                "The profile change has not reached {domain} yet. {} It is tried again.",
                sentence(error)
            ),
            true,
        ),
        (None, _) => (
            format!("The profile change is on its way to {domain}."),
            false,
        ),
    })
}

/// The account's page.
#[component]
pub fn social_account_detail(state: State, row: SocialAccountRow) -> NodeHandle {
    let accounts = state.social.accounts;
    let actor = row.info.actor.clone();
    let account_state = row.info.state;
    let domain = domain_of(&actor).to_owned();
    let name = row
        .info
        .display_name
        .as_deref()
        .map_or_else(|| "—".into(), name_for_window);
    let device = crate::actions::sync()
        .map(|sync| sync.social.device_name().to_owned())
        .unwrap_or_else(|| "this computer".into());
    let key = format!("A key made on this computer (“{device}”), kept in the system keyring");
    let pending = pending_line(&row).map(|(text, bad)| {
        rsx! { p { class: if bad { "settings-hint trouble" } else { "settings-hint" }, {text} } }
    });
    let (line_actor, connected_actor, again, removing) =
        (actor.clone(), actor.clone(), actor.clone(), actor.clone());
    let profile_row = row.clone();
    // A trouble state is shown with how to end it; otherwise the profile.
    let action = if trouble(account_state) {
        rsx! {
            Button {
                variant: "default",
                size: "sm",
                onclick: move || accounts.add.open_again(again.clone()),
                "Sign in again…"
            }
        }
    } else {
        rsx! {
            Button {
                variant: "default",
                size: "sm",
                onclick: move || accounts.profile.open(&profile_row),
                "Profile…"
            }
        }
    };
    rsx! {
        div { class: "account-detail",
            h2 { {shown_actor(&actor)} }
            span {
                class: if trouble(account_state) { "account-state trouble" } else { "account-state" },
                {|| {
                    let connected = !accounts.connected_to(&line_actor).is_empty();
                    format!("OFSCP · {}", state_line(account_state, connected, &line_actor))
                }}
            }
            div { class: "facts",
                span { class: "fact-name", "Name" }
                span { {name} }
                span { class: "fact-name", "Provider" }
                span { {row.facts.provider_line()} }
                span { class: "fact-name", "Groups" }
                span { {row.facts.groups_line()} }
                span { class: "fact-name", "Connected to" }
                span { {|| connected_line(&accounts.connected_to(&connected_actor))} }
                span { class: "fact-name", "Signs in with" }
                span { {key} }
            }
            {pending}
            div { class: "account-actions",
                {action}
                span { class: "spacer" }
                Button {
                    variant: "outline",
                    color: "red",
                    size: "sm",
                    onclick: move || accounts.removing.set(Some(removing.clone())),
                    "Sign out and remove"
                }
            }
            p { class: "settings-hint",
                {format!("Sign out tells {domain} to forget this computer's key. Your groups and messages stay on their providers.")}
            }
        }
    }
}

/// The providers an account is connected to, or a dash.
pub fn connected_line(providers: &[String]) -> String {
    if providers.is_empty() {
        "—".to_owned()
    } else {
        providers.join(", ")
    }
}

/// Asks before a social account is signed out and removed.
#[component]
pub fn confirm_social_removal(state: State) -> NodeHandle {
    let accounts = state.social.accounts;
    let confirm = move || {
        if let Some(actor) = accounts.removing.get() {
            accounts.remove(state, actor);
        }
        accounts.removing.set(None);
    };
    rsx! {
        Modal {
            opened_fn: move || accounts.removing.get().is_some(),
            onclose: move || accounts.removing.set(None),
            title: "",
            size: "sm",
            div { class: "dialog",
                h2 { class: "dialog-title", "Sign out and remove this account?" }
                p { class: "dialog-hint", {|| removal_text(accounts.removing.get().as_deref())} }
                div { class: "dialog-actions",
                    Button { variant: "default", size: "sm", onclick: move || accounts.removing.set(None), "Keep it" }
                    Button { variant: "filled", color: "red", size: "sm", onclick: confirm, "Sign out and remove" }
                }
            }
        }
    }
}

/// What signing out and removing `actor` does.
pub fn removal_text(actor: Option<&str>) -> String {
    let Some(actor) = actor else {
        return String::new();
    };
    format!(
        "{} will be signed out: {} is told to forget this computer's key, and what Postrinch keeps of the account is deleted from this computer. Your groups and messages stay on their providers; you can add it again later.",
        shown_actor(actor),
        domain_of(actor)
    )
}

pub const CSS: &str = r#"
.social-rows { display: contents; }
.social-dot { background: var(--accent); }
"#;

#[cfg(test)]
mod tests {
    use postrinch_commands::SocialAccountFacts;
    use rinch::testing::TestApp;

    use super::*;
    use crate::social_new_message::tests::account;

    #[test]
    fn the_state_is_said_as_the_mockup_says_it() {
        assert_eq!(row_line(SocialAccountState::Active, true), "Connected");
        assert_eq!(
            row_line(SocialAccountState::NeedsSignIn, false),
            "Needs to sign in"
        );
        let full = state_line(SocialAccountState::NeedsSignIn, false, "joe@forumall.app");
        assert!(full.starts_with("Needs to sign in: forumall.app no longer accepts"));
        assert_eq!(connected_line(&[]), "—");
        assert_eq!(
            connected_line(&["forumall.app".into(), "ofscp.org".into()]),
            "forumall.app, ofscp.org"
        );
    }

    #[test]
    fn who_can_read_private_messages_is_said_once_under_the_social_accounts() {
        let state = State::with(crate::appearance::Settings::default());
        let mut app =
            TestApp::builder(move |__scope| rsx! { div { {social_rows(__scope, state)} } })
                .size(320, 400)
                .mount();
        app.settle();
        let said = |app: &TestApp| -> Vec<String> {
            app.query_all(".settings-hint")
                .iter()
                .map(|n| n.text_content().unwrap_or_default())
                .collect()
        };
        assert!(said(&app).is_empty(), "no social account, nothing said");

        let row = |actor: &str| SocialAccountRow {
            info: account(actor, SocialAccountState::Active),
            facts: SocialAccountFacts::default(),
        };
        let accounts = state.social.accounts;
        accounts
            .list
            .set(vec![row("ada@a.example"), row("ada@b.example")]);
        app.settle();
        assert_eq!(said(&app), [NOT_ENCRYPTED]);
        assert_eq!(app.query_all(".account-row").len(), 2);
        let all = app.query(".social-rows").unwrap().text_content();
        assert!(all.unwrap().ends_with(NOT_ENCRYPTED), "after every row");

        accounts.list.set(Vec::new());
        app.settle();
        assert!(said(&app).is_empty(), "the last account is gone");
    }
}
