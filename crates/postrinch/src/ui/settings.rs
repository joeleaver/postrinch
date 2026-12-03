//! Settings: Accounts, General, Reading, Labels, Rules, Agents, Appearance and
//! About, after their mockups. Other sections arrive with what they
//! configure.

use postrinch_commands::AccountInfo;
use postrinch_model::{AccountState, EmailAddress, SignInMethod};
use rinch::prelude::*;

use crate::appearance::Appearance;
use crate::state::{SettingsSection, State, View};
use crate::sync::thousands;
use crate::ui::about::about;
use crate::ui::account_color;
use crate::ui::agent_dialogs::agent_dialogs;
use crate::ui::agents_settings::agents_page;
use crate::ui::general_settings::general;
use crate::ui::imap_account::imap_account_detail;
use crate::ui::labels::labels_page;
use crate::ui::reading_settings::reading;
use crate::ui::rule_editor::rule_editor;
use crate::ui::rules_page::rules_page;
use crate::ui::social_account::{confirm_social_removal, social_account_detail, social_rows};

#[component]
pub fn settings(state: State) -> NodeHandle {
    rsx! {
        div { class: "settings",
            nav { class: "settings-nav",
                div { class: "settings-title", "Settings" }
                {section_link(__scope, state, SettingsSection::Accounts, "Accounts")}
                {section_link(__scope, state, SettingsSection::General, "General")}
                {section_link(__scope, state, SettingsSection::Reading, "Reading")}
                {section_link(__scope, state, SettingsSection::Notifications, "Notifications")}
                {section_link(__scope, state, SettingsSection::Labels, "Labels")}
                {section_link(__scope, state, SettingsSection::Rules, "Rules")}
                {section_link(__scope, state, SettingsSection::Agents, "Agents")}
                {section_link(__scope, state, SettingsSection::Appearance, "Appearance")}
                {section_link(__scope, state, SettingsSection::About, "About")}
            }
            match state.settings_section.get() {
                SettingsSection::Accounts => {accounts(__scope, state)},
                SettingsSection::General => {general(__scope, state)},
                SettingsSection::Reading => {reading(__scope, state)},
                SettingsSection::Notifications => {crate::ui::notices_settings::notices_page(__scope, state)},
                SettingsSection::Labels => {labels_page(__scope, state)},
                SettingsSection::Rules => {rules_page(__scope, state)},
                SettingsSection::Agents => {agents_page(__scope, state)},
                SettingsSection::Appearance => {appearance(__scope, state)},
                SettingsSection::About => {about(__scope, state)},
            }
            {confirm_removal(__scope, state)}
            {confirm_social_removal(__scope, state)}
            {agent_dialogs(__scope, state)}
            {rule_editor(__scope, state)}
        }
    }
}

#[component]
fn accounts(state: State) -> NodeHandle {
    rsx! {
        div { class: "settings-page",
            section { class: "settings-accounts",
                div { class: "settings-accounts-head",
                    h1 { "Accounts" }
                    Button { variant: "filled", size: "xs", onclick: move || state.adding.open(), "Add account…" }
                }
                for (i, info) in state.accounts.get().into_iter().enumerate() {
                    div { key: format!("{}|{:?}", info.account.address.key(), info.account.state),
                        {account_row(__scope, state, info.clone(), i)}
                    }
                }
                {social_rows(__scope, state)}
                if state.accounts.get().is_empty() && state.social.accounts.list.get().is_empty() {
                    p { class: "settings-hint", "No accounts yet. Add one to start." }
                }
            }
            main { class: "settings-main",
                for notice in state.notice.shown() {
                    div {
                        key: notice.text.clone(),
                        class: if notice.trouble { "notice trouble" } else { "notice" },
                        {notice.text.clone()}
                    }
                }
                for row in state.social.accounts.shown_row() {
                    div { key: format!("{row:?}"),
                        {social_account_detail(__scope, state, row.clone())}
                    }
                }
                for info in shown(state) {
                    div { key: format!("{info:?}"),
                        match info.account.imap.clone() {
                            Some(settings) => {imap_account_detail(__scope, state, info.clone(), settings)},
                            None => {account_detail(__scope, state, info.clone())},
                        }
                    }
                }
            }
        }
    }
}

/// Light, dark, or whatever the system prefers.
#[component]
fn appearance(state: State) -> NodeHandle {
    rsx! {
        main { class: "settings-main",
            h1 { class: "settings-heading", "Appearance" }
            div { class: "choices",
                {choice(__scope, state, Appearance::System, "Match the system", "Light or dark as your desktop is; dark when it does not say.")}
                {choice(__scope, state, Appearance::Light, "Light", "Always light.")}
                {choice(__scope, state, Appearance::Dark, "Dark", "Always dark.")}
            }
            p { class: "settings-hint", {move || system_line(state.system_dark.get())} }
        }
    }
}

#[component]
fn section_link(state: State, which: SettingsSection, name: &'static str) -> NodeHandle {
    rsx! {
        div {
            class: {move || if state.settings_section.get() == which { "folder chosen" } else { "folder" }},
            onclick: move || state.settings_section.set(which),
            {name}
        }
    }
}

#[component]
fn choice(state: State, which: Appearance, name: &'static str, about: &'static str) -> NodeHandle {
    rsx! {
        div {
            class: {move || if state.appearance.get() == which { "choice chosen" } else { "choice" }},
            onclick: move || state.set_appearance(which),
            span { class: "choice-name", {name} }
            span { class: "choice-about", {about} }
        }
    }
}

fn system_line(system_dark: bool) -> &'static str {
    if system_dark {
        "Your system prefers dark, or does not say."
    } else {
        "Your system prefers light."
    }
}

/// The IMAP account whose page Settings shows, if one's is: its Folders
/// list is read while it is (`AccountFolders::follow`).
pub(crate) fn imap_page(state: State) -> Option<EmailAddress> {
    if state.view.get() != View::Settings
        || state.settings_section.get() != SettingsSection::Accounts
    {
        return None;
    }
    shown(state)
        .filter(|info| info.account.imap.is_some())
        .map(|info| info.account.address)
}

/// The mail account the detail pane shows: the chosen one, or the first;
/// none while a social account's page is shown.
fn shown(state: State) -> Option<AccountInfo> {
    if state.social.accounts.shown_row().is_some() {
        return None;
    }
    let accounts = state.accounts.get();
    let chosen = state.account_shown.get();
    accounts
        .iter()
        .find(|a| Some(&a.account.address) == chosen.as_ref())
        .or_else(|| accounts.first())
        .cloned()
}

/// What of an account is on this computer: "1 message · 1 downloaded
/// whole".
pub(crate) fn here_line(info: &AccountInfo) -> String {
    let messages = match info.messages {
        1 => "1 message".to_owned(),
        n => format!("{} messages", thousands(n)),
    };
    format!(
        "{messages} · {} downloaded whole",
        thousands(info.downloaded)
    )
}

pub(crate) fn state_line(state: &AccountState) -> (String, bool) {
    match state {
        AccountState::Active => ("Signed in".to_owned(), false),
        AccountState::NeedsSignIn(reason) => (format!("Needs to sign in: {reason}"), true),
    }
}

#[component]
fn account_row(state: State, info: AccountInfo, index: usize) -> NodeHandle {
    let address = info.account.address.clone();
    let chosen = address.clone();
    let (line, trouble) = state_line(&info.account.state);
    let dot = format!("background: {}", account_color(index));
    rsx! {
        div {
            class: {move || {
                let here = shown(state).is_some_and(|s| s.account.address == chosen);
                if here { "account-row chosen" } else { "account-row" }
            }},
            onclick: move || {
                // The person moved on: what was said before (the account
                // just removed, say) no longer stands.
                state.notice.drop_said();
                state.social.accounts.shown.set(None);
                state.account_shown.set(Some(address.clone()));
            },
            span { class: "dot", style: {dot.clone()} }
            div { class: "account-row-text",
                span { class: "account-address", {info.account.address.to_string()} }
                span { class: if trouble { "account-state trouble" } else { "account-state" }, {line} }
            }
        }
    }
}

#[component]
fn account_detail(state: State, info: AccountInfo) -> NodeHandle {
    let address = info.account.address.clone();
    let (line, trouble) = state_line(&info.account.state);
    let syncing = address.clone();
    let here = here_line(&info);
    let (again, remove) = (address.clone(), address.clone());
    rsx! {
        div { class: "account-detail",
            h2 { {address.to_string()} }
            span { class: if trouble { "account-state trouble" } else { "account-state" },
                {format!("Google · {line}")}
            }
            div { class: "facts",
                span { class: "fact-name", "Sync" }
                span { {move || sync_line(state, &syncing)} }
                span { class: "fact-name", "On this computer" }
                span { {here} }
            }
            div { class: "account-actions",
                Button { variant: "default", size: "sm", onclick: move || state.sign_in(Some(again.clone())), "Sign in again" }
                Button { variant: "default", size: "sm", onclick: move || state.sync_now(), "Sync now" }
                span { class: "spacer" }
                Button { variant: "outline", color: "red", size: "sm", onclick: move || state.removing.set(Some(remove.clone())), "Remove from Postrinch" }
            }
            p { class: "settings-hint",
                "Removing an account deletes its mail from this computer and signs Postrinch out of it. Nothing is deleted from Gmail."
            }
        }
    }
}

/// What an account's sync is doing, as the sidebar says it.
pub(crate) fn sync_line(state: State, account: &EmailAddress) -> String {
    state
        .sync
        .get()
        .into_iter()
        .find(|s| &s.account == account)
        .map(|s| s.line)
        .unwrap_or_else(|| "Waiting for the next check".to_owned())
}

/// Asks before an account is removed.
#[component]
fn confirm_removal(state: State) -> NodeHandle {
    let confirm = move || {
        if let Some(account) = state.removing.get() {
            state.remove_account(account);
        }
        state.removing.set(None);
    };
    rsx! {
        Modal {
            opened_fn: move || state.removing.get().is_some(),
            onclose: move || state.removing.set(None),
            title: "",
            size: "sm",
            div { class: "dialog",
                h2 { class: "dialog-title", "Remove this account?" }
                p { class: "dialog-hint", {move || removal_text(state, state.removing.get().as_ref())} }
                div { class: "dialog-actions",
                    Button { variant: "default", size: "sm", onclick: move || state.removing.set(None), "Keep it" }
                    Button { variant: "filled", color: "red", size: "sm", onclick: confirm, "Remove" }
                }
            }
        }
    }
}

fn removal_text(state: State, account: Option<&EmailAddress>) -> String {
    let Some(a) = account else {
        return String::new();
    };
    let imap = state
        .accounts
        .get()
        .into_iter()
        .find(|info| &info.account.address == a)
        .and_then(|info| info.account.imap);
    // A password is forgotten; a browser sign-in is signed out of.
    let (server, leaves) = match imap.map(|settings| settings.sign_in) {
        None => ("Gmail", "Postrinch will be signed out of it"),
        Some(SignInMethod::OAuth2 { .. }) => ("the server", "Postrinch will be signed out of it"),
        Some(SignInMethod::Password | SignInMethod::SeparateSmtpPassword) => {
            ("the server", "its password forgotten")
        }
    };
    format!(
        "{a} and all its mail will be deleted from this computer, and {leaves}. Nothing is deleted from {server}; you can add it again later."
    )
}
