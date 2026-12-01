//! Messages, after the Social mockup's "Messages" state: the people the
//! person has private conversations with, the one something was last said
//! with first, and the head and banner of the conversation beside them.

use postrinch_commands::SocialConversation;
use postrinch_model::Timestamp;
use postrinch_store::PlaceRef;
use rinch::prelude::*;

use crate::social_messages::{banner, last_line, presence_class, presence_word};
use crate::social_stream_shown::{author_names, face_color, initial};
use crate::social_ui::{is_place, place_ref};
use crate::state::State;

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
    rsx! {
        section { class: "sdm-list", aria-label: "Conversations",
            div { class: "sdm-list-head", h2 { class: "sdm-title", "Messages" } }
            div { class: "sdm-rows",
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
    let address = author_names(&with).1;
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
            onclick: move || state.choose_social_tab(Some(place.clone())),
            {face}
            div { class: "sdm-row-main",
                div { class: "sdm-top",
                    span { class: "sdm-name", {move || name.get()} }
                    span { class: "sdm-address", {address} }
                    span { class: "sdm-time", {move || time.get()} }
                }
                div { class: "sdm-under",
                    span { class: "sdm-last", {move || line.get()} }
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

/// A person's face, with their presence on it.
fn face(__scope: &mut RenderScope, state: State, account: &str, with: &str) -> NodeHandle {
    let (account, user) = (account.to_owned(), with.to_owned());
    let class = Memo::new(move || presence_class(state.presence_of(&account, &user)));
    let style = format!("background: {}", face_color(with));
    let letter = initial(with);
    rsx! {
        span { class: "sdm-face",
            span { class: "smsg-av", style: style, {letter} }
            span { class: {move || class.get()} }
        }
    }
}

/// Who the conversation is with, over it: their name, address and
/// presence, and the banner saying who can read it.
#[component]
pub fn conversation_head(state: State) -> NodeHandle {
    let with = Memo::new(move || state.open_conversation().map(|p| (p.place.account, p.name)));
    rsx! {
        div { class: "sdm-about",
            for (account, with) in with.get() {
                div { key: format!("{account}|{with}"),
                    {head_of(__scope, state, account.clone(), with.clone())}
                }
            }
        }
    }
}

#[component]
fn head_of(state: State, account: String, with: String) -> NodeHandle {
    let face = face(__scope, state, &account, &with);
    let said = banner(&account, &with);
    let address = author_names(&with).1;
    let sub = {
        let (account, with) = (account.clone(), with.clone());
        Memo::new(move || {
            let word = presence_word(state.presence_of(&account, &with));
            if word.is_empty() {
                address.clone()
            } else {
                format!("{address} \u{b7} {word}")
            }
        })
    };
    let name = Memo::new(move || state.person_name(&account, &with));
    rsx! {
        div {
            div { class: "social-head",
                div { class: "social-head-row",
                    {face}
                    h2 { class: "social-title",
                        span { class: "social-name", {move || name.get()} }
                        span { class: "social-sub", {move || sub.get()} }
                    }
                }
            }
            div { class: "sdm-banner", {said} }
        }
    }
}

pub const CSS: &str = r#"
.sdm-list { width: 320px; flex: none; display: flex; flex-direction: column; min-height: 0; border-right: 1px solid var(--line); }
.sdm-list-head { display: flex; align-items: center; min-height: 30px; padding: 10px 16px; border-bottom: 1px solid var(--line-soft); }
.sdm-title { flex: 1; margin: 0; font-size: 16px; font-weight: 700; }
.sdm-rows { flex: 1; min-height: 0; overflow-y: auto; }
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
.sdm-banner { margin: 10px 14px 0; padding: 8px 12px; border-radius: 8px; font-size: 12.5px; background: var(--accent-tint); color: var(--accent-ink); }
"#;

#[cfg(test)]
#[path = "social_messages_tests.rs"]
mod tests;
