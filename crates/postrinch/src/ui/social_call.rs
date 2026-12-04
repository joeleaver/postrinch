//! A call channel open, after the Social mockup's "Call channel, a call
//! on" and "Call channel, quiet": a call channel holds calls, not
//! messages, so in place of a stream it shows who is in the call on, as
//! the provider last told of it, with who started it and since when if
//! known; or that nobody is in one. Either way it says Postrinch can't
//! join calls yet. It follows the channel's record as it changes.

use rinch::prelude::*;

use crate::social_call::{Call, call_on, is_call_channel};
use crate::social_stream_shown::{author_names, face_color, initial};
use crate::state::State;

/// Whether what is open is a call channel, shown on its own.
pub fn shows_call(state: State) -> bool {
    state
        .social
        .shown_place()
        .is_some_and(|p| is_call_channel(&p))
}

#[component]
pub fn social_call(state: State) -> NodeHandle {
    let place = Memo::new(move || state.social.shown_place().filter(is_call_channel));
    let call = Memo::new(move || place.get().as_ref().and_then(call_on));
    let name = Memo::new(move || {
        (place.get())
            .map(|p| postrinch_model::name_for_window(&p.name))
            .unwrap_or_default()
    });
    let account = Memo::new(move || place.get().map(|p| p.place.account).unwrap_or_default());
    let on = Memo::new(move || call.get().is_some());
    let people = Memo::new(move || call.get().map(|c| c.people).unwrap_or_default());
    let started_by = Memo::new(move || call.get().and_then(|c| c.started_by));
    rsx! {
        div { class: "scall",
            if on.get() {
                span { class: "scall-live", {move || call.get().map(|c| live_line(&c)).unwrap_or_default()} }
                div { class: "scall-who",
                    for user in people.get() {
                        div { key: user.clone(),
                            {person(__scope, state, account, user.clone(), started_by)}
                        }
                    }
                }
            } else {
                span { class: "scall-glyph", "\u{25d6}" }
                b { {move || format!("No call in {} right now", name.get())} }
            }
            p { class: "scall-cant", "This is a call channel. Postrinch can't join calls yet." }
        }
    }
}

/// "In a call", and since when if known.
fn live_line(call: &Call) -> String {
    match call.since {
        Some(at) => format!(
            "In a call \u{b7} since {}",
            crate::dates::short(at, &crate::dates::now())
        ),
        None => "In a call".into(),
    }
}

/// One person in the call: their face, name and address, and whether
/// they started it. The address is shown always, so the name alone
/// beside it.
fn person(
    __scope: &mut RenderScope,
    state: State,
    account: Memo<String>,
    user: String,
    started_by: Memo<Option<String>>,
) -> NodeHandle {
    let face = format!("background: {}", face_color(&user));
    let address = postrinch_model::name_for_window(&author_names(&user).1);
    let (named, starter) = (user.clone(), user.clone());
    let started =
        Memo::new(move || (started_by.get()).is_some_and(|s| s.eq_ignore_ascii_case(&starter)));
    rsx! {
        div { class: "scall-person",
            span { class: "scall-av", style: face, {initial(&user)} }
            span { class: "scall-name", {move || state.person_name(&account.get(), &named)} }
            span { class: "scall-h", {address} }
            span {
                class: "scall-h scall-started",
                style: {move || if started.get() { "" } else { "display: none" }},
                "started it"
            }
        }
    }
}

pub const CSS: &str = r#"
.scall { flex: 1; min-height: 0; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 14px; padding: 24px; text-align: center; color: var(--muted); }
.scall-glyph { font-size: 30px; color: var(--faint); line-height: 1; }
.scall b { color: var(--ink); font-size: 15px; }
.scall-live { display: inline-flex; align-items: center; gap: 6px; font-size: 12px; font-weight: 600; color: var(--green-ink); text-transform: uppercase; letter-spacing: .04em; }
.scall-live::before { content: ""; width: 7px; height: 7px; border-radius: 50%; background: var(--green-ink); }
.scall-who { display: flex; flex-direction: column; gap: 6px; min-width: 240px; text-align: left; }
.scall-person { display: flex; align-items: center; gap: 10px; font-size: 13px; color: var(--ink); }
.scall-av { width: 26px; height: 26px; border-radius: 50%; flex-shrink: 0; color: #fff; font-weight: 700; font-size: 11px; display: flex; align-items: center; justify-content: center; }
.scall-h { color: var(--faint); font-size: 12px; }
.scall-started { margin-left: auto; }
.scall-cant { margin: 0; font-size: 12.5px; color: var(--muted); max-width: 320px; }
"#;

#[cfg(test)]
#[path = "social_call_tests.rs"]
mod tests;
