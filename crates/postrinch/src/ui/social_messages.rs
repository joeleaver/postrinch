//! Messages, after the Social mockup's "Messages" state: the people the
//! person has private conversations with, the one something was last said
//! with first, and the head of the conversation beside them.

use std::rc::Rc;

use postrinch_commands::SocialConversation;
use postrinch_model::{Timestamp, name_for_window};
use postrinch_ofscp::ofscp_core::wire::Availability;
use postrinch_store::PlaceRef;
use rinch::prelude::*;

use crate::social_messages::{
    Awaited, head_line, last_line, presence_class, presence_word, row_to,
};
use crate::social_new_message::off_line;
use crate::social_stream_shown::{author_names, initial};
use crate::social_ui::{is_place, place_ref};
use crate::state::State;
use crate::ui::icons::{Icon, icon};
use crate::ui::social_face;

/// The list of people.
#[component]
pub fn messages_list(state: State) -> NodeHandle {
    let refs = Memo::new(move || {
        state.social.conversations.with(|list| {
            list.iter()
                .flatten()
                .map(|c| (place_ref(&c.place), c.place.name.clone()))
                .collect::<Vec<_>>()
        })
    });
    let none = Memo::new(move || none_yet(state));
    let narrow = state.social.messages.narrow;
    rsx! {
        section { class: {move || if narrow.get() { "sdm-list alone" } else { "sdm-list" }}, aria-label: "Conversations",
            div { class: "sdm-list-head",
                h2 { class: "sdm-title", "Messages" }
                button {
                    class: "list-write",
                    title: "New message",
                    aria-label: "New message",
                    disabled: {move || !state.may_message()},
                    onclick: move || state.start_message(),
                    {icon(__scope, Icon::Write)}
                }
            }
            if none.get() {
                div { class: "sdm-none", "Nobody yet." }
            }
            div { class: "sdm-rows", style: {move || if none.get() { "display: none" } else { "" }},
                // Keyed by whose it is, so a row stays through what changes in it.
                for (place, with) in refs.get() {
                    div { key: format!("{}|{}", place.account, place.id),
                        {row(__scope, state, place.clone(), with.clone())}
                    }
                }
            }
        }
    }
}

#[component]
fn row(state: State, place: PlaceRef, with: String) -> NodeHandle {
    let at = place.clone();
    let here = Memo::new(move || {
        state.social.conversations.with(|list| {
            list.iter()
                .flatten()
                .find(|c| is_place(&c.place, &at))
                .cloned()
        })
    });
    let chosen = {
        let at = place.clone();
        Memo::new(move || {
            state
                .social
                .open_tab()
                .is_some_and(|t| t.id == at.id && t.account.eq_ignore_ascii_case(&at.account))
        })
    };
    let unread = Memo::new(move || here.get().map_or(0, |c| c.place.unread));
    let name = {
        let (account, with) = (place.account.clone(), with.clone());
        Memo::new(move || state.person_name(&account, &with))
    };
    let time = Memo::new(move || here.get().map(|c| time_of(&c)).unwrap_or_default());
    let line = Memo::new(move || {
        here.get()
            .map(|c| last_line(c.last.as_ref()))
            .unwrap_or_default()
    });
    let to = {
        let account = place.account.clone();
        Memo::new(move || {
            let accounts = state.social.messages.accounts;
            accounts.with(|a| row_to(a, &account)).unwrap_or_default()
        })
    };
    let address = name_for_window(&author_names(&with).1);
    let face = face(__scope, state, &place.account, &with);
    rsx! {
        div {
            class: {move || match (chosen.get(), unread.get() > 0) {
                (true, true) => "sdm-row chosen unread",
                (true, false) => "sdm-row chosen",
                (false, true) => "sdm-row unread",
                (false, false) => "sdm-row",
            }},
            role: "button",
            title: with,
            aria-pressed: {move || if chosen.get() { "true" } else { "false" }},
            onclick: move || state.open_social_conversation(place.clone()),
            {face}
            div { class: "sdm-row-main",
                div { class: "sdm-top",
                    span { class: "sdm-name", {move || name.get()} }
                    span { class: "sdm-address", {address} }
                    span { class: "sdm-time", {move || time.get()} }
                }
                div { class: "sdm-under",
                    div { class: "sdm-last",
                        span { class: "sdm-to", {move || to.get()} }
                        span { {move || line.get()} }
                    }
                    span {
                        class: "sdm-unread",
                        style: {move || if unread.get() > 0 { "" } else { "display: none" }},
                        {move || unread.get().to_string()}
                    }
                }
            }
        }
    }
}

/// When something was last said; nothing where nothing was.
fn time_of(c: &SocialConversation) -> String {
    c.last
        .as_ref()
        .map(|l| crate::dates::short(Timestamp::from_millis(l.at), &crate::dates::now()))
        .unwrap_or_default()
}

/// A person's presence, as far as `account` can tell now: signed out, it
/// can't.
pub fn presence(state: State, account: &str, user: &str) -> Option<Availability> {
    match state.message_off(account) {
        Some(_) => None,
        None => state.presence_of(account, user),
    }
}

/// Whether the conversations are loaded, and there are none.
fn none_yet(state: State) -> bool {
    let list = state.social.conversations;
    list.with(|l| l.as_ref().is_some_and(Vec::is_empty))
}

/// The conversation's place while there are none.
#[component]
pub fn nobody(state: State) -> NodeHandle {
    let awaited = Memo::new(move || state.awaited_conversation());
    let none = Memo::new(move || none_yet(state));
    let shown = Memo::new(move || awaited.get().is_some() || none.get());
    rsx! {
        div { class: "sdm-nobody", style: {move || if shown.get() { "" } else { "display: none" }},
            // One chosen and waited for is said first, not "no messages yet".
            if let Some(awaited) = awaited.get() {
                span { class: "sdm-awaited", role: "status",
                    {match awaited {
                        Awaited::Opening => "Opening the conversation\u{2026}",
                        Awaited::Gone => "This conversation is no longer here: its account was removed.",
                    }}
                }
            } else {
                b { "No private messages yet" }
                span { {move || if state.may_message() {
                    "Write to anyone who has an account on a social provider."
                } else {
                    "Add a social account in Settings, then write to anyone who has one."
                }} }
                button {
                    class: "social-btn filled",
                    disabled: {move || !state.may_message()},
                    onclick: move || state.start_message(),
                    "New message"
                }
            }
        }
    }
}

/// In the composer's place, while nothing can be written as the account.
/// What was being written is kept for when it can.
#[component]
pub fn composer_off(state: State, to: PlaceRef) -> NodeHandle {
    let label = Memo::new(move || {
        let places = state.social.open_places();
        let name = places.iter().find(|p| is_place(p, &to));
        let name = name.map(|p| state.social_place_label(p));
        format!("Sign in to write to {}", name.unwrap_or_default())
    });
    rsx! {
        div { class: "scomp sdm-off",
            div { class: "scomp-box sdm-off-box",
                span { {move || label.get()} }
                button { class: "scomp-send", disabled: true, "Send" }
            }
        }
    }
}

/// A person's face, with their presence on it.
pub fn face(__scope: &mut RenderScope, state: State, account: &str, with: &str) -> NodeHandle {
    let (account, user) = (account.to_owned(), with.to_owned());
    let class = Memo::new(move || presence_class(presence(state, &account, &user)));
    let picture = social_face::face(__scope, state, with, initial(with), "smsg-av");
    rsx! {
        span { class: "sdm-face",
            {picture}
            span { class: {move || class.get()} }
        }
    }
}

/// Who the conversation is with, over it: their name, address and
/// presence.
#[component]
pub fn conversation_head(state: State) -> NodeHandle {
    let with = Memo::new(move || state.open_conversation().map(|p| (place_ref(&p), p.name)));
    rsx! {
        div { class: "sdm-about",
            for (place, with) in with.get() {
                div { key: format!("{}|{}|{with}", place.account, place.id),
                    {head_of(__scope, state, place.clone(), with.clone())}
                }
            }
        }
    }
}

#[component]
fn head_of(state: State, place: PlaceRef, with: String) -> NodeHandle {
    let account = place.account.clone();
    let CallButton {
        may,
        ended,
        go,
        forget,
    } = call_button(state, place);
    let face = face(__scope, state, &account, &with);
    let address = name_for_window(&author_names(&with).1);
    let sub = {
        let (account, with) = (account.clone(), with.clone());
        Memo::new(move || {
            let word = presence_word(presence(state, &account, &with));
            let accounts = state.social.messages.accounts.with(Vec::len);
            head_line(&address, word, accounts, &account)
        })
    };
    let off = {
        let account = account.clone();
        Memo::new(move || state.message_off(&account).map(|s| off_line(s, &account)))
    };
    let again = account.clone();
    let name = Memo::new(move || state.person_name(&account, &with));
    let ui = state.social.messages;
    rsx! {
        div {
            for said in ended.get() {
                div { key: said.clone(), class: "sdm-notice", role: "status",
                    span { {said.clone()} }
                    button { class: "social-ghost", onclick: { let forget = forget.clone(); move || forget() }, "Dismiss" }
                }
            }
            for why in off.get() {
                div { key: why.clone(), class: "sdm-notice", role: "status",
                    span { {why.clone()} }
                    button {
                        class: "social-ghost",
                        onclick: { let again = again.clone(); move || state.social.accounts.add.open_again(again.clone()) },
                        "Sign in\u{2026}"
                    }
                }
            }
            div { class: "social-head",
                div { class: "social-head-row",
                    if ui.narrow.get() {
                        button {
                            class: "social-ghost",
                            title: "Back to Messages",
                            onclick: move || state.choose_social_tab(None),
                            "\u{2190}"
                        }
                    }
                    {face}
                    h2 { class: "social-title",
                        span { class: "social-name", {move || name.get()} }
                        span { class: "social-sub", {move || sub.get()} }
                    }
                    button {
                        class: "social-ghost sdm-call",
                        title: "Call",
                        aria-label: "Call",
                        style: {move || if may.get() { "" } else { "display: none" }},
                        onclick: move || go(),
                        {icon(__scope, Icon::Phone)}
                    }
                    button {
                        class: "social-ghost",
                        aria-pressed: {move || if ui.profile.get() { "true" } else { "false" }},
                        onclick: move || state.toggle_social_profile(),
                        "Profile"
                    }
                }
            }
        }
    }
}

fn call_button(state: State, place: PlaceRef) -> CallButton {
    crate::call_join::learn_takes(state, place.clone());
    let ui = state.social.call;
    let (asked, here, gone, forgotten) = (place.clone(), place.clone(), place.clone(), place);
    CallButton {
        may: Memo::new(move || {
            ui.takes_calls(&asked) == Some(true)
                && ui.live.with(Option::is_none)
                && ui.ready.with(Option::is_none)
        }),
        ended: Memo::new(move || ui.ended_in(&gone)),
        go: Rc::new(move || ui.get_ready(here.clone())),
        forget: Rc::new(move || ui.forget_ended(&forgotten)),
    }
}

/// The conversation's call: whether Call is offered (its host takes
/// private calls, and no call is on or getting ready), how the last call
/// ended, and what Call and dismissing that do.
#[derive(Clone)]
struct CallButton {
    may: Memo<bool>,
    ended: Memo<Option<String>>,
    go: Rc<dyn Fn()>,
    forget: Rc<dyn Fn()>,
}

pub const CSS: &str = r#"
.sdm-call { display: flex; align-items: center; }
.sdm-list { width: 320px; flex: none; display: flex; flex-direction: column; min-height: 0; border-right: 1px solid var(--line); }
.sdm-list-head { display: flex; align-items: center; min-height: 30px; padding: 10px 16px; border-bottom: 1px solid var(--line-soft); }
.sdm-title { flex: 1; margin: 0; font-size: 16px; font-weight: 700; }
.sdm-rows { flex: 1; min-height: 0; overflow-y: auto; }
.sdm-list.alone { width: auto; flex: 1; border-right: none; }
.sdm-list .list-write:disabled { opacity: .5; cursor: default; }
.sdm-none { display: flex; flex: 1; align-items: center; justify-content: center; color: var(--muted); }
.sdm-nobody { flex: 1; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 10px; color: var(--muted); }
.sdm-nobody b { font-size: 15px; color: var(--ink); }
.sdm-notice { display: flex; align-items: center; gap: 10px; padding: 8px 16px; background: var(--warn-bg); border-bottom: 1px solid var(--warn-line); font-size: 13px; }
.sdm-notice span { flex: 1; min-width: 0; }
.sdm-notice button { flex: none; }
.sdm-off-box { display: flex; align-items: center; opacity: .55; padding: 8px 10px; }
.sdm-off-box span { flex: 1; color: var(--muted); }
.sdm-to { color: var(--faint); font-weight: 400; }
.sdm-row { display: flex; align-items: center; gap: 10px; padding: 10px 14px; border-bottom: 1px solid var(--line-soft); cursor: pointer; }
.sdm-row:hover { background: var(--row-hover); }
.sdm-row.chosen { background: var(--accent-tint); }
.sdm-row-main { flex: 1; min-width: 0; }
.sdm-face { position: relative; flex: none; }
.sdm-dot { position: absolute; right: -1px; bottom: -1px; width: 9px; height: 9px; border-radius: 50%; border: 2px solid var(--surface); background: #2f8a55; }
.sdm-dot.away { background: #c2621a; }
.sdm-dot.dnd { background: #b3261e; }
.sdm-dot.none { display: none; }
.sdm-top { display: flex; align-items: baseline; gap: 6px; font-size: 12.5px; color: var(--muted); }
.sdm-name { flex: none; max-width: 55%; color: var(--ink); font-size: 13px; font-weight: 600; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
.sdm-address { flex: 1; min-width: 0; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
.sdm-time { flex: none; white-space: nowrap; }
.sdm-under { display: flex; align-items: center; gap: 8px; min-height: 19px; margin-top: 1px; }
.sdm-last { flex: 1; min-width: 0; max-height: 38px; font-size: 13px; line-height: 19px; color: var(--muted); overflow: hidden; overflow-wrap: anywhere; }
.sdm-row.unread .sdm-last { color: var(--ink); font-weight: 600; }
.sdm-unread { flex: none; padding: 0 6px; border-radius: 9px; background: var(--accent); color: #fff; font-size: 11px; font-weight: 600; }
"#;

#[cfg(test)]
#[path = "social_messages_tests.rs"]
mod tests;
