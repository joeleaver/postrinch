//! One person on the call's stage, after the calls mockup's tiles: their
//! camera, or their picture while it is off; their name, crossed
//! microphone and headphones while muted or deafened; a green ring (voice)
//! or outline (video) while they speak; and, for a moderator, ⋯ with what
//! they may do to them ("Moderator actions"). A person whose link is
//! being brought back is dimmed, saying so ("Someone's connection
//! drops"). In the speaker view's strip
//! a click pins them to the stage, and "+N" lists those it has no room for.

use std::rc::Rc;

use postrinch_calls::MediaView;
use postrinch_social::Moderation;
use rinch::prelude::*;

use crate::call_act::{Act, OnAct};
use crate::call_stage::{Layout, Tile, Video};
use crate::call_ui::channel_id;
use crate::social_call::is_call_channel;
use crate::social_stream_shown::initial;
use crate::ui::call_screen::Screen;
use crate::ui::icons::{Icon, icon};
use crate::ui::social_face::face;

#[component]
pub fn call_tile(screen: Screen, key: String, in_strip: bool, act: OnAct) -> NodeHandle {
    let tile = {
        let key = key.clone();
        Memo::new(move || screen.with_stage(|s| s.as_ref().and_then(|s| s.tile(&key))))
    };
    let voice = Memo::new(move || {
        screen.with_stage(|s| s.as_ref().is_some_and(|s| s.layout == Layout::Voice))
    });
    let first = tile.get().unwrap_or_else(|| Tile {
        key: key.clone(),
        ..Tile::default()
    });
    let me = first.me;
    // One's own picture is one's account's.
    let user = if me {
        screen.account.get()
    } else {
        first.user.clone()
    };
    let picture = face(__scope, screen.state, &user, initial(&user), "ctile-av");
    let named = user.clone();
    let name = Memo::new(move || match me {
        true => "You".to_owned(),
        false => screen.state.person_name(&screen.account.get(), &named),
    });
    let video = Memo::new(move || tile.get().and_then(|t| t.video));
    let flag =
        move |pick: fn(&Tile) -> bool| Memo::new(move || tile.get().is_some_and(|t| pick(&t)));
    // A tile reconnecting says only that: what it heard of them last may
    // no longer hold.
    let (muted, deafened, speaking, reconnecting) = (
        flag(|t| t.muted && !t.reconnecting),
        flag(|t| t.deafened && !t.reconnecting),
        flag(|t| t.speaking),
        flag(|t| t.reconnecting),
    );
    // The group's owner is never the target of a moderator's action.
    let owner = {
        let user = first.user.clone();
        Memo::new(move || (screen.owner.get()).is_some_and(|o| o.eq_ignore_ascii_case(&user)))
    };
    let moderates =
        Memo::new(move || !me && !in_strip && !owner.get() && screen.powers.get().over_people());
    let pin = key.clone();
    let ui = screen.ui;
    rsx! {
        div {
            class: {move || tile_class(voice.get(), speaking.get(), in_strip)},
            onclick: move || if in_strip { ui.pin(Some(pin.clone())) },
            for shown in video.get() {
                div { key: shown.id.clone(), class: "ctile-cam", {camera(__scope, &shown)} }
            }
            div { class: "ctile-face", style: {move || shown(video.get().is_none())}, {picture} }
            span { class: "ctile-tag",
                span { class: "ctile-off", style: {move || shown(muted.get())}, {icon(__scope, Icon::MicOff)} }
                span { class: "ctile-off", style: {move || shown(deafened.get())}, {icon(__scope, Icon::DeafOff)} }
                span { class: "ctile-name", {move || name.get()} }
            }
            if reconnecting.get() {
                div { class: "ctile-dim", role: "status", b { "Reconnecting\u{2026}" } }
            }
            if moderates.get() {
                {moderator_menu(__scope, screen, tile, name, act.clone())}
            }
        }
    }
}

fn tile_class(voice: bool, speaking: bool, in_strip: bool) -> &'static str {
    match (voice, speaking, in_strip) {
        (true, true, _) => "ctile voice speaking",
        (true, false, _) => "ctile voice",
        (false, true, true) => "ctile video speaking pins",
        (false, false, true) => "ctile video pins",
        (false, true, false) => "ctile video speaking",
        (false, false, false) => "ctile video",
    }
}

fn shown(on: bool) -> &'static str {
    if on { "" } else { "display: none" }
}

/// A camera's picture: its track while the call has it, else the tile's
/// dark until it arrives.
pub(super) fn camera(__scope: &mut RenderScope, video: &Video) -> NodeHandle {
    match crate::call_join::track(&video.id) {
        Some(track) => rsx! {
            MediaView { track: track, mirrored: video.mirrored, style: "width: 100%; height: 100%;" }
        },
        None => rsx! { div { class: "ctile-dark" } },
    }
}

/// ⋯ on someone's tile: what a moderator may do to them, as the mockup's
/// menu lists it; "Move to ▸" lists the group's other call channels.
fn moderator_menu(
    __scope: &mut RenderScope,
    screen: Screen,
    tile: Memo<Option<Tile>>,
    name: Memo<String>,
    act: OnAct,
) -> NodeHandle {
    let open = Signal::new(false);
    let moving = Signal::new(false);
    let powers = screen.powers;
    let targets = Memo::new(move || move_targets(screen));
    let held =
        move |pick: fn(&Tile) -> bool| Memo::new(move || tile.get().is_some_and(|t| pick(&t)));
    let (server_muted, server_deafened) = (held(|t| t.server_muted), held(|t| t.server_deafened));
    let user = Memo::new(move || tile.get().map(|t| t.user).unwrap_or_default());
    let move_act = act.clone();
    let doing = move |what: Moderation| {
        let act = act.clone();
        move || {
            open.set(false);
            act(Act::Moderate {
                user: user.get(),
                what: what.clone(),
            });
        }
    };
    let mute = {
        let act = doing(Moderation::ServerMute(true));
        let lift = doing(Moderation::ServerMute(false));
        move || if server_muted.get() { lift() } else { act() }
    };
    let deafen = {
        let act = doing(Moderation::ServerDeafen(true));
        let lift = doing(Moderation::ServerDeafen(false));
        move || if server_deafened.get() { lift() } else { act() }
    };
    let remove = doing(Moderation::Remove);
    let mover: Rc<dyn Fn(String)> = Rc::new(move |to: String| {
        open.set(false);
        moving.set(false);
        move_act(Act::Moderate {
            user: user.get(),
            what: Moderation::Move { to },
        });
    });
    rsx! {
        div { class: "ctile-more",
            DropdownMenu {
                opened_fn: move || open.get(),
                on_close: move || { open.set(false); moving.set(false); },
                position: "bottom-end",
                width: "220px",
                DropdownMenuTarget {
                    button {
                        class: "ctile-more-btn",
                        title: "Moderator actions",
                        aria-haspopup: "menu",
                        onclick: move || { moving.set(false); open.update(|o| *o = !*o) },
                        {icon(__scope, Icon::More)}
                    }
                }
                DropdownMenuDropdown {
                    div { class: "cmenu", role: "menu",
                        if moving.get() {
                            div { class: "cmenu-t", {move || format!("Move {} to", name.get())} }
                            for (title, id) in targets.get() {
                                button {
                                    key: id.clone(),
                                    class: "rinch-dropdown-menu__item cmenu-item",
                                    role: "menuitem",
                                    onclick: { let (mover, id) = (mover.clone(), id.clone()); move || mover(id.clone()) },
                                    {title.clone()}
                                }
                            }
                        } else {
                            div { class: "cmenu-t", {move || name.get()} }
                            if powers.get().mute {
                                button { class: "rinch-dropdown-menu__item cmenu-item", role: "menuitem", onclick: mute.clone(),
                                    {move || if server_muted.get() { "Unmute for everyone" } else { "Mute for everyone" }}
                                }
                            }
                            if powers.get().deafen {
                                button { class: "rinch-dropdown-menu__item cmenu-item", role: "menuitem", onclick: deafen.clone(),
                                    {move || if server_deafened.get() { "Undeafen for everyone" } else { "Deafen for everyone" }}
                                }
                            }
                            if powers.get().move_out && !targets.get().is_empty() {
                                button { class: "rinch-dropdown-menu__item cmenu-item", role: "menuitem", onclick: move || moving.set(true),
                                    "Move to \u{25b8}"
                                }
                            }
                            if powers.get().remove {
                                hr { class: "cmenu-hr" }
                                button { class: "rinch-dropdown-menu__item cmenu-item stop", role: "menuitem", onclick: remove.clone(),
                                    "Remove from call"
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// The group's other call channels one may move someone to (`call:move`
/// in each, as in the call's own, §9.6): by name, with their own ids, as
/// the provider names them in a move.
fn move_targets(screen: Screen) -> Vec<(String, String)> {
    let state = screen.state;
    let Some(here) = screen.ui.live.with(|l| l.as_ref().map(|l| l.place.clone())) else {
        return Vec::new();
    };
    let mut known = state.social.open_places();
    known.extend(state.social.choices.with(|c| c.places.clone()));
    let group = known
        .iter()
        .find(|p| crate::social_ui::is_place(p, &here))
        .and_then(|p| p.place.group.clone());
    let Some(group) = group else {
        return Vec::new();
    };
    let mut targets: Vec<(String, String)> = Vec::new();
    for info in known {
        let ours = info.place.account.eq_ignore_ascii_case(&here.account)
            && info.place.group.as_deref() == Some(group.as_str())
            && info.place.id != here.id
            && is_call_channel(&info)
            && info.call_powers.move_out;
        let Some(id) = channel_id(&info.place.id).filter(|_| ours) else {
            continue;
        };
        if !targets.iter().any(|(_, known)| known == id) {
            let title = postrinch_model::name_for_window(&info.name);
            targets.push((title, id.to_owned()));
        }
    }
    targets
}

/// "+N" in the speaker view's strip: those it has no room for, listed;
/// a click on one pins them to the stage.
#[component]
pub fn more_tile(screen: Screen) -> NodeHandle {
    let open = Signal::new(false);
    let more = Memo::new(move || {
        screen.with_stage(|s| {
            s.as_ref()
                .map(|s| s.more.iter().filter_map(|k| s.tile(k)).collect::<Vec<_>>())
                .unwrap_or_default()
        })
    });
    let account = screen.account;
    let state = screen.state;
    rsx! {
        div { class: "cstrip-more",
            DropdownMenu {
                opened_fn: move || open.get(),
                on_close: move || open.set(false),
                position: "top-end",
                width: "220px",
                DropdownMenuTarget {
                    button {
                        class: "ctile-plus",
                        title: "Everyone else in the call",
                        aria-haspopup: "menu",
                        onclick: move || open.update(|o| *o = !*o),
                        {move || format!("+{}", more.get().len())}
                    }
                }
                DropdownMenuDropdown {
                    div { class: "cmenu", role: "menu",
                        for tile in more.get() {
                            button {
                                key: tile.key.clone(),
                                class: "rinch-dropdown-menu__item cmenu-item",
                                role: "menuitem",
                                onclick: {
                                    let key = tile.key.clone();
                                    move || { open.set(false); screen.ui.pin(Some(key.clone())) }
                                },
                                {state.person_name(&account.get(), &tile.user)}
                            }
                        }
                    }
                }
            }
        }
    }
}

pub const CSS: &str = r#"
.ctile { flex: 1; min-width: 0; min-height: 0; position: relative; border-radius: 10px; background: #23262d; display: flex; align-items: center; justify-content: center; }
.ctile.voice { width: 180px; height: 180px; flex: none; flex-direction: column; gap: 12px; background: #1d2026; }
.ctile.pins { cursor: pointer; }
.ctile-face { display: flex; }
.ctile-av { width: 72px; height: 72px; border-radius: 50%; color: #fff; font-weight: 700; font-size: 26px; display: flex; align-items: center; justify-content: center; overflow: hidden; }
.cstrip .ctile-av { width: 40px; height: 40px; font-size: 15px; }
.ctile.voice .ctile-av { width: 84px; height: 84px; font-size: 28px; }
.ctile.voice.speaking .ctile-av { box-shadow: 0 0 0 3px #1d2026, 0 0 0 6px var(--live); }
.ctile.video.speaking::after { content: ""; position: absolute; left: 0; top: 0; right: 0; bottom: 0; border-radius: 10px; box-shadow: inset 0 0 0 3px var(--live); pointer-events: none; }
.ctile-cam, .ctile-dark { position: absolute; left: 0; top: 0; right: 0; bottom: 0; display: flex; border-radius: inherit; overflow: hidden; }
.ctile-dark { background: #000; }
.ctile-tag { position: absolute; left: 8px; bottom: 8px; display: flex; align-items: center; gap: 5px; padding: 2px 7px; border-radius: 5px; background: rgba(0,0,0,.55); color: #fff; font-size: 12px; max-width: calc(100% - 16px); overflow: hidden; white-space: nowrap; }
.ctile.voice .ctile-tag { position: static; background: none; padding: 0; font-size: 13px; color: var(--on-stage-control); }
.ctile-off { display: flex; color: #f08a83; }
.ctile-off svg { width: 15px; height: 15px; }
.ctile-dim { position: absolute; left: 0; top: 0; right: 0; bottom: 0; border-radius: inherit; background: rgba(13,15,18,.7); display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 6px; color: #e7e9ee; font-size: 13px; }
.ctile-more { position: absolute; right: 6px; top: 6px; }
.ctile-more-btn { width: 28px; height: 28px; border: 0; border-radius: 14px; display: flex; align-items: center; justify-content: center; background: rgba(0,0,0,.35); color: var(--on-stage-control); cursor: pointer; }
.ctile-more-btn:hover { background: var(--stage-control); }
.cstrip-more { display: flex; width: 96px; }
.cstrip-more .rinch-dropdown-menu, .cstrip-more .rinch-dropdown-menu__target { display: flex; flex: 1; }
.ctile-plus { flex: 1; border: 0; border-radius: 10px; background: #1d2026; color: var(--on-stage); font: inherit; font-size: 13px; cursor: pointer; }
.cmenu { display: flex; flex-direction: column; }
.cmenu-t { font-size: 11.5px; font-weight: 600; color: var(--faint); text-transform: uppercase; letter-spacing: .05em; padding: 8px 10px 4px; }
.cmenu-item { display: flex; align-items: center; gap: 8px; padding: 6px 10px; border: 0; border-radius: 5px; background: transparent; color: var(--ink); font: inherit; font-size: 13px; text-align: left; cursor: pointer; }
.cmenu .cmenu-item:hover, .cmenu .cmenu-item:focus { background: var(--hover); }
.cmenu-item.stop { color: var(--stop); }
.cmenu-item.pick { background: var(--accent-tint); color: var(--accent-ink); font-weight: 600; }
.cmenu-x { width: 14px; flex-shrink: 0; }
.cmenu-hr { border: 0; border-top: 1px solid var(--line-soft); margin: 4px 0; }
"#;
