//! A call's place, after the calls mockup's "Channel, a call on",
//! "Channel, quiet", "Getting ready" and "Call ended": a call channel
//! holds calls, not messages, so in place of a stream it shows who is in
//! the call on, as the provider last told of it, with who started it and
//! since when if known, and Join under them; or that nobody is in one, and
//! Start a call. Either goes through getting ready (`call_ready.rs`) in
//! the same place, and the call, once joined, is shown here
//! (`call_screen.rs`). A private conversation whose call one is getting
//! ready for or in shows them in place of its messages the same way.
//!
//! Back in the place after a call, it says how the call ended.

use std::rc::Rc;

use postrinch_commands::SocialPlaceInfo;
use rinch::prelude::*;

use crate::call_ready::{Heading, Ready};
use crate::call_ui::Here;
use crate::social_call::{Call, call_on, is_call_channel};
use crate::social_stream_shown::{author_names, initial};
use crate::social_ui::place_ref;
use crate::state::State;
use crate::ui::social_face::face;

/// What the place shown shows of calls, if anything: a call channel
/// always; a conversation while one is getting ready for its call or in
/// it.
fn call_shown(state: State) -> Option<(SocialPlaceInfo, Here)> {
    let place = state.social.shown_place()?;
    let here = state.social.call.here(&place_ref(&place));
    (here != Here::Nothing || is_call_channel(&place)).then_some((place, here))
}

/// Whether what is open shows a call's place on its own.
pub fn shows_call(state: State) -> bool {
    call_shown(state).is_some()
}

/// Whether the place shown is the one whose call one is in.
pub fn live_here(state: State) -> bool {
    call_shown(state).is_some_and(|(_, here)| here == Here::Live)
}

#[component]
pub fn social_call(state: State) -> NodeHandle {
    // Each place, and each of its states, built anew: what one shows is
    // of the place it was built for.
    let here = Memo::new(move || call_shown(state).map(|(info, here)| (place_ref(&info), here)));
    rsx! {
        div { class: "scall-at",
            for (at, here) in here.get() {
                div { key: format!("{}|{}|{here:?}", at.account, at.id), class: "scall-at",
                    match here {
                        Here::Live => {crate::ui::call_screen::call_screen(__scope, state, (state.social.call.reach.get().acting)(state))},
                        Here::Ready => {getting_ready(__scope, state)},
                        Here::Nothing => {channel(__scope, state)},
                    }
                }
            }
        }
    }
}

/// Getting ready for the call of the place shown, on the devices: who is
/// in the call, or that one starts, or whom it calls.
#[component]
fn getting_ready(state: State) -> NodeHandle {
    let ui = state.social.call;
    let ready = Ready::new(crate::call_ready_devices::remembered());
    (ui.reach.get().devices)(state, ready);
    let info = rinch::untracked(|| call_shown(state)).map(|(info, _)| info);
    let Some(info) = info else {
        return rsx! { div {} };
    };
    let place = place_ref(&info);
    let direct = !is_call_channel(&info);
    let account = info.place.account.clone();
    let shown = Memo::new(move || state.social.shown_place());
    let heading = Memo::new(move || {
        let Some(info) = shown.get() else {
            return Heading::InCall(Vec::new());
        };
        if direct {
            return Heading::Call(state.person_name(&account, &info.name));
        }
        match call_on(&info) {
            Some(call) => Heading::InCall(
                (call.people.iter())
                    .map(|user| state.person_name(&account, user))
                    .collect(),
            ),
            None => Heading::Start(postrinch_model::name_for_window(&info.name)),
        }
    });
    let on_join: crate::call_ready::OnJoin =
        Rc::new(move |joining| crate::call_join::join(state, place.clone(), direct, joining));
    crate::ui::call_ready::call_ready(
        __scope,
        ready,
        heading,
        on_join,
        Rc::new(move || ui.cancel()),
    )
}

/// A call channel, not being joined: who is in its call, with Join; or
/// that nobody is, with Start a call; and how one's last call there ended.
#[component]
fn channel(state: State) -> NodeHandle {
    let ui = state.social.call;
    let place = Memo::new(move || state.social.shown_place().filter(is_call_channel));
    let at = Memo::new(move || place.get().map(|p| place_ref(&p)));
    if let Some(at) = rinch::untracked(|| at.get()) {
        crate::call_join::learn_takes(state, at);
    }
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
    let takes = Memo::new(move || at.get().and_then(|at| ui.takes_calls(&at)));
    // One call at a time: none is offered while one is on, or getting
    // ready, in another place.
    let may_go = Memo::new(move || takes.get() == Some(true) && ui.free());
    let ended = Memo::new(move || at.get().and_then(|at| ui.ended_in(&at)));
    let go = move || {
        if let Some(at) = at.get() {
            ui.get_ready(at);
        }
    };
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
            for said in ended.get() {
                span { key: said.clone(), class: "scall-ended", {said.clone()} }
            }
            if may_go.get() {
                button {
                    class: "social-btn filled scall-go",
                    onclick: go,
                    {move || if on.get() { "Join" } else { "Start a call" }}
                }
            }
            if takes.get() == Some(false) {
                p { class: "scall-cant", "This provider doesn't host calls." }
            }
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
    let face = face(__scope, state, &user, initial(&user), "scall-av");
    let address = postrinch_model::name_for_window(&author_names(&user).1);
    let (named, starter) = (user.clone(), user.clone());
    let started =
        Memo::new(move || (started_by.get()).is_some_and(|s| s.eq_ignore_ascii_case(&starter)));
    rsx! {
        div { class: "scall-person",
            {face}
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
.scall-at { flex: 1; min-height: 0; display: flex; flex-direction: column; }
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
.scall-ended { font-size: 13px; color: var(--muted); }
.scall-go { margin-top: 4px; }
.scall-cant { margin: 0; font-size: 12.5px; color: var(--muted); max-width: 320px; }
"#;

#[cfg(test)]
#[path = "social_call_tests.rs"]
mod tests;
