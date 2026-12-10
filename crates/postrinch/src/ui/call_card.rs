//! The call card at the foot of the sidebar, after the calls mockup's "In
//! another channel" and "In Mail, with video"
//! (`design/mockups/ofscp-calls.html`): while the call is on and away
//! from what is shown (`call_away.rs`), in every mode, it says the call's
//! channel and group, how long it has gone and who speaks; under that,
//! one's microphone, deafen, camera and Leave, red, at the right. With
//! someone's camera on, the speaker's video shows above it. A click on the
//! card, or on the video, goes back to the call.
//!
//! What the person does goes to the same [`OnAct`] as the call screen's,
//! and what the buttons show is the engine's (`call_own.rs`), so the card
//! and the screen never disagree.

use rinch::prelude::*;

use crate::call_act::{Act, OnAct};
use crate::call_away::{go_back, line, on_card, speaking};
use crate::call_own::Own;
use crate::call_stage::Video;
use crate::social_stream_shown::initial;
use crate::state::State;
use crate::ui::call_controls::mic_title;
use crate::ui::call_tile::camera;
use crate::ui::icons::{Icon, icon};
use crate::ui::social_face::face;

/// The card, while the call is away from what is shown.
#[component]
pub fn call_card(state: State) -> NodeHandle {
    let away = Memo::new(move || crate::call_away::away(state));
    rsx! {
        div {
            class: "ccard-at",
            style: {move || if away.get() { "" } else { "display: none" }},
            if away.get() {
                {card(__scope, state, (state.social.call.reach.get().acting)(state))}
            }
        }
    }
}

#[component]
fn card(state: State, act: OnAct) -> NodeHandle {
    let ui = state.social.call;
    let Own {
        joined,
        none,
        muted,
        opening,
        deafened,
        camera_on,
        ..
    } = Own::of(ui);
    let tick = Signal::new(0u64);
    set_interval(1000, move || tick.update(|t| *t += 1));
    let account = Memo::new(move || {
        (ui.live
            .with(|l| l.as_ref().map(|l| l.place.account.clone())))
        .unwrap_or_default()
    });
    let title = Memo::new(move || {
        ui.live.with(|l| match l {
            Some(l) if l.direct => l.from.name.clone(),
            Some(l) => format!("\u{25d6} {}", l.from.name),
            None => String::new(),
        })
    });
    let speakers = Memo::new(move || {
        let account = account.get();
        ui.view.with(|v| {
            (v.iter().flat_map(|v| &v.others))
                .filter(|o| o.speaking)
                .map(|o| state.person_name(&account, &o.user))
                .collect::<Vec<_>>()
        })
    });
    let said = Memo::new(move || {
        tick.get();
        let group = ui
            .live
            .with(|l| l.as_ref().and_then(|l| l.from.group.clone()));
        let speaking = speaking(&speakers.get());
        line(
            group.as_deref(),
            ui.running().as_deref(),
            speaking.as_deref(),
        )
    });
    let (mute, deafen, film, leave) = (act.clone(), act.clone(), act.clone(), act);
    rsx! {
        div { class: "ccard", role: "group", aria-label: "The call",
            {video(__scope, state, account)}
            div { class: "ccard-top", title: "Back to the call", onclick: move || go_back(state),
                div {
                    b { class: "ccard-name", {move || title.get()} }
                    small { class: "ccard-line", {move || said.get()} }
                }
            }
            div { class: "ccard-mini",
                button {
                    class: {move || off(muted.get())},
                    disabled: {move || !joined.get()},
                    title: {move || mic_title(muted.get(), opening.get(), none.get())},
                    onclick: move || mute(Act::Mute(!muted.get())),
                    span { class: "ccard-icon", style: {move || shown(!muted.get())}, {icon(__scope, Icon::Mic)} }
                    span { class: "ccard-icon", style: {move || shown(muted.get())}, {icon(__scope, Icon::MicOff)} }
                }
                button {
                    class: {move || off(deafened.get())},
                    disabled: {move || !joined.get()},
                    title: {move || if deafened.get() { "Undeafen" } else { "Deafen" }},
                    onclick: move || deafen(Act::Deafen(!deafened.get())),
                    span { class: "ccard-icon", style: {move || shown(!deafened.get())}, {icon(__scope, Icon::Deaf)} }
                    span { class: "ccard-icon", style: {move || shown(deafened.get())}, {icon(__scope, Icon::DeafOff)} }
                }
                button {
                    class: {move || off(!camera_on.get())},
                    disabled: {move || !joined.get()},
                    title: {move || if camera_on.get() { "Turn the camera off" } else { "Turn the camera on" }},
                    onclick: move || film(Act::Camera(!camera_on.get())),
                    span { class: "ccard-icon", style: {move || shown(camera_on.get())}, {icon(__scope, Icon::Camera)} }
                    span { class: "ccard-icon", style: {move || shown(!camera_on.get())}, {icon(__scope, Icon::CameraOff)} }
                }
                button {
                    class: "ccard-btn leave",
                    title: "Leave the call",
                    onclick: move || leave(Act::Leave),
                    {icon(__scope, Icon::HangUp)}
                }
            }
        }
    }
}

/// With someone's camera on, the speaker's above the card, named as on
/// their tile; a click goes back to the call.
fn video(__scope: &mut RenderScope, state: State, account: Memo<String>) -> NodeHandle {
    let ui = state.social.call;
    let on = Memo::new(move || {
        let last = ui.choices.with(|c| c.last_spoke.clone());
        ui.view.with(|v| {
            v.as_ref()
                .and_then(|v| on_card(v, last.as_deref()).cloned())
        })
    });
    // Built anew for each person and each of their tracks; the rest
    // follows in place.
    let shown = Memo::new(move || on.get().map(|o| (o.session, o.user, o.video)));
    let flag = move |pick: fn(&crate::call_stage::Other) -> bool| {
        Memo::new(move || on.get().is_some_and(|o| pick(&o)))
    };
    let muted = flag(|o| o.muted || o.server_muted);
    let deafened = flag(|o| o.deafened || o.server_deafened);
    rsx! {
        div { class: "ccard-vids", style: {move || shown_tag(shown.get().is_some())},
            for (session, user, track) in shown.get() {
                div {
                    key: format!("{session}|{track:?}"),
                    class: "ccard-vid",
                    title: "Back to the call",
                    onclick: move || go_back(state),
                    {picture(__scope, state, &user, track.clone())}
                    span { class: "ctile-tag",
                        span { class: "ctile-off", style: {move || shown_tag(muted.get())}, {icon(__scope, Icon::MicOff)} }
                        span { class: "ctile-off", style: {move || shown_tag(deafened.get())}, {icon(__scope, Icon::DeafOff)} }
                        span { class: "ctile-name", {name(__scope, state, account, user.clone())} }
                    }
                }
            }
        }
    }
}

/// Someone's name, as the account in the call knows them.
fn name(
    __scope: &mut RenderScope,
    state: State,
    account: Memo<String>,
    user: String,
) -> NodeHandle {
    rsx! { span { {move || state.person_name(&account.get(), &user)} } }
}

/// A camera's picture or, until its track arrives, `user`'s face, as
/// their tile on the call screen shows it.
fn picture(
    __scope: &mut RenderScope,
    state: State,
    user: &str,
    track: Option<String>,
) -> NodeHandle {
    match track {
        Some(id) => {
            let video = Video {
                id,
                mirrored: false,
            };
            rsx! { div { class: "ctile-cam", {camera(__scope, &video)} } }
        }
        None => {
            let face = face(__scope, state, user, initial(user), "ccard-av");
            rsx! { div { class: "ccard-face", {face} } }
        }
    }
}

/// A control's look: dark while what it controls is off, as the
/// mockup's are.
fn off(is_off: bool) -> &'static str {
    if is_off { "ccard-btn off" } else { "ccard-btn" }
}

fn shown(on: bool) -> &'static str {
    if on { "display: flex" } else { "display: none" }
}

fn shown_tag(on: bool) -> &'static str {
    if on { "" } else { "display: none" }
}

pub const CSS: &str = r#"
.ccard-at { flex-shrink: 0; }
.ccard { border: 1px solid var(--line); background: var(--surface); border-radius: 8px; padding: 8px; display: flex; flex-direction: column; gap: 8px; }
.ccard-vids { display: flex; flex-direction: column; }
.ccard-vid { height: 118px; border-radius: 6px; position: relative; overflow: hidden; background: var(--stage); cursor: pointer; }
.ccard-face { position: absolute; left: 0; top: 0; right: 0; bottom: 0; display: flex; align-items: center; justify-content: center; }
.ccard-av { width: 56px; height: 56px; border-radius: 50%; color: #fff; font-weight: 700; font-size: 22px; display: flex; align-items: center; justify-content: center; overflow: hidden; }
.ccard-top { display: flex; align-items: center; gap: 8px; cursor: pointer; }
.ccard-top div { flex: 1; min-width: 0; font-size: 12.5px; line-height: 1.3; }
.ccard-name { display: block; font-size: 13px; color: var(--live); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
.ccard-line { display: block; color: var(--muted); font-size: 12.5px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
.ccard-mini { display: flex; gap: 6px; }
.ccard-btn { flex: 1; min-width: 0; height: 30px; border: 0; border-radius: 6px; padding: 0; background: var(--hover); color: var(--ink-2); display: flex; align-items: center; justify-content: center; cursor: pointer; font: inherit; }
.ccard-btn.off { background: var(--ink); color: var(--surface); }
.ccard-btn.leave { background: var(--stop); color: #fff; }
.ccard-btn:disabled { opacity: .5; cursor: default; }
.ccard-icon { align-items: center; }
.ccard-btn svg { width: 15px; height: 15px; }
"#;

#[cfg(test)]
#[path = "call_card_visual_tests.rs"]
mod visual_tests;
