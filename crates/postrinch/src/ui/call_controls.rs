//! The call's controls, after the calls mockup's foot of the stage: the
//! call's clock, then one's microphone (▾ switches it, and the speaker,
//! "Switching microphone"), deafen, camera (▾ switches it), share screen
//! (reading "Stop sharing", lit, while one shares: "Screen share"), the layout
//! button while anyone's camera is on, and Leave, red, at the right; with
//! ▾ for End for everyone where one may end the call ("Ending for
//! everyone").
//!
//! A control that is off is light, as the mockup's are.

use postrinch_calls::Device;
use rinch::prelude::*;

use crate::call_act::{Act, OnAct};
use crate::call_own::Own;
use crate::call_stage::Layout;
use crate::ui::call_screen::Screen;
use crate::ui::icons::{Icon, icon};

/// The system default's entry in a device menu, first.
const SYSTEM_DEFAULT: &str = "System default";

/// Which device menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Menu {
    Microphone,
    Camera,
}

#[component]
pub fn call_controls(screen: Screen, act: OnAct) -> NodeHandle {
    let ui = screen.ui;
    let Own {
        joined,
        none,
        muted,
        opening,
        deafened,
        camera_on,
        sharing,
    } = Own::of(ui);
    let layout = Memo::new(move || screen.with_stage(|s| s.as_ref().map(|s| s.layout)));
    let tick = Signal::new(0u64);
    set_interval(1000, move || tick.update(|t| *t += 1));
    let clock = Memo::new(move || {
        tick.get();
        match ui.running() {
            Some(went) => format!("\u{25d6} {} \u{b7} {went}", screen.name.get()),
            None => format!("\u{25d6} {}", screen.name.get()),
        }
    });
    let (mute, deafen, camera) = (act.clone(), act.clone(), act.clone());
    let (mic_menu, cam_menu, share, leave) = (act.clone(), act.clone(), act.clone(), act);
    rsx! {
        div { class: "cctl-bar",
            span { class: "cctl-clock", {move || clock.get()} }
            span { class: "cctl-fill" }
            div { class: {move || mic_class(muted.get(), opening.get())},
                button {
                    class: "cctl-main",
                    disabled: {move || !joined.get()},
                    title: {move || mic_title(muted.get(), opening.get(), none.get())},
                    onclick: move || mute(Act::Mute(!muted.get())),
                    span { class: "cctl-icon", style: {move || shown(!muted.get())}, {icon(__scope, Icon::Mic)} }
                    span { class: "cctl-icon", style: {move || shown(muted.get())}, {icon(__scope, Icon::MicOff)} }
                    span { class: "cctl-opening", style: {move || shown_inline(opening.get())}, "Opening\u{2026}" }
                    span { class: "cctl-none", style: {move || shown_inline(none.get())}, "No microphone" }
                }
                {device_menu(__scope, screen, Menu::Microphone, mic_menu)}
            }
            button {
                class: {move || pill_class(deafened.get())},
                disabled: {move || !joined.get()},
                title: {move || if deafened.get() { "Undeafen" } else { "Deafen" }},
                onclick: move || deafen(Act::Deafen(!deafened.get())),
                span { class: "cctl-icon", style: {move || shown(!deafened.get())}, {icon(__scope, Icon::Deaf)} }
                span { class: "cctl-icon", style: {move || shown(deafened.get())}, {icon(__scope, Icon::DeafOff)} }
            }
            div { class: {move || pill_class(!camera_on.get())},
                button {
                    class: "cctl-main",
                    disabled: {move || !joined.get()},
                    title: {move || if camera_on.get() { "Turn the camera off" } else { "Turn the camera on" }},
                    onclick: move || camera(Act::Camera(!camera_on.get())),
                    span { class: "cctl-icon", style: {move || shown(camera_on.get())}, {icon(__scope, Icon::Camera)} }
                    span { class: "cctl-icon", style: {move || shown(!camera_on.get())}, {icon(__scope, Icon::CameraOff)} }
                }
                {device_menu(__scope, screen, Menu::Camera, cam_menu)}
            }
            // Only where rinch-rtc can capture a screen: Linux for now
            // (joeleaver/rinch#3265 covers macOS and Windows).
            if postrinch_calls::Screen::SUPPORTED {
                button {
                    class: {move || if sharing.get() { "cctl on" } else { "cctl" }},
                    disabled: {move || !joined.get()},
                    title: {move || if sharing.get() { "Stop sharing your screen" } else { "Share your screen or a window" }},
                    onclick: { let share = share.clone(); move || share(Act::Share(!sharing.get())) },
                    {icon(__scope, Icon::Screen)}
                    span { style: {move || shown_inline(sharing.get())}, "Stop sharing" }
                }
            }
            button {
                class: "cctl",
                style: {move || shown(matches!(layout.get(), Some(Layout::Grid | Layout::Speaker)))},
                title: {move || if layout.get() == Some(Layout::Speaker) { "Everyone on the stage" } else { "The speaker on the stage" }},
                onclick: move || ui.choose_layout(match layout.get() {
                    Some(Layout::Speaker) => Layout::Grid,
                    _ => Layout::Speaker,
                }),
                span { class: "cctl-icon", style: {move || shown(layout.get() != Some(Layout::Speaker))}, {icon(__scope, Icon::Focus)} }
                span { class: "cctl-icon", style: {move || shown(layout.get() == Some(Layout::Speaker))}, {icon(__scope, Icon::Grid)} }
            }
            span { class: "cctl-fill" }
            span { class: "cctl-clock" }
            {leave_button(__scope, screen, leave)}
        }
    }
}

fn pill_class(off: bool) -> &'static str {
    if off { "cctl off" } else { "cctl" }
}

fn shown(on: bool) -> &'static str {
    if on { "display: flex" } else { "display: none" }
}

fn shown_inline(on: bool) -> &'static str {
    if on {
        "display: inline"
    } else {
        "display: none"
    }
}

/// The microphone's pill: light while muted, and marked while a
/// microphone opens, so a press meanwhile is seen to count.
fn mic_class(muted: bool, opening: bool) -> &'static str {
    match (muted, opening) {
        (true, true) => "cctl off opening",
        (true, false) => "cctl off",
        (false, true) => "cctl opening",
        (false, false) => "cctl",
    }
}

/// The microphone button's title: what pressing it does, and that the
/// microphone is still opening, or that there is none.
pub(super) fn mic_title(muted: bool, opening: bool, none: bool) -> &'static str {
    if none {
        return "No microphone: press to open the one chosen";
    }
    match (muted, opening) {
        (true, true) => "Unmute (the microphone is opening)",
        (true, false) => "Unmute",
        (false, true) => "Mute (the microphone is opening)",
        (false, false) => "Mute",
    }
}

/// ▾ on the microphone or the camera: the devices to switch to, the one
/// in use ticked; under the microphones, the speakers.
fn device_menu(__scope: &mut RenderScope, screen: Screen, menu: Menu, act: OnAct) -> NodeHandle {
    let ui = screen.ui;
    let open = Signal::new(false);
    let opener = act.clone();
    let title = match menu {
        Menu::Microphone => "Switch microphone",
        Menu::Camera => "Switch camera",
    };
    let first = Memo::new(move || {
        ui.devices.with(|l| match menu {
            Menu::Microphone => l.microphones.clone(),
            Menu::Camera => l.cameras.clone(),
        })
    });
    let first_chosen = Memo::new(move || {
        ui.choice.with(|c| match menu {
            Menu::Microphone => c.microphone.clone(),
            Menu::Camera => c.camera.clone(),
        })
    });
    let speakers = Memo::new(move || ui.devices.with(|l| l.speakers.clone()));
    let speaker = Memo::new(move || ui.choice.with(|c| c.speaker.clone()));
    let choose_first = {
        let act = act.clone();
        move |id: Option<String>| {
            open.set(false);
            act(match menu {
                Menu::Microphone => Act::Microphone(id),
                Menu::Camera => Act::CameraDevice(id),
            });
        }
    };
    let choose_speaker = move |id: Option<String>| {
        open.set(false);
        act(Act::Speaker(id));
    };
    rsx! {
        DropdownMenu {
            opened_fn: move || open.get(),
            on_close: move || open.set(false),
            position: "top-start",
            width: "290px",
            DropdownMenuTarget {
                button {
                    class: "cctl-chev",
                    title: title,
                    aria-haspopup: "menu",
                    onclick: move || {
                        if !open.get() {
                            opener(Act::ListDevices);
                        }
                        open.update(|o| *o = !*o);
                    },
                    "\u{25be}"
                }
            }
            DropdownMenuDropdown {
                div { class: "cmenu", role: "menu",
                    div { class: "cmenu-t", {match menu { Menu::Microphone => "Microphone", Menu::Camera => "Camera" }} }
                    {devices(__scope, first, first_chosen, choose_first)}
                    if menu == Menu::Microphone {
                        hr { class: "cmenu-hr" }
                        div { class: "cmenu-t", "Speaker" }
                        {devices(__scope, speakers, speaker, choose_speaker.clone())}
                    }
                }
            }
        }
    }
}

/// A device list: the system default, then each device, the one chosen
/// ticked.
fn devices(
    __scope: &mut RenderScope,
    listed: Memo<Vec<Device>>,
    chosen: Memo<Option<String>>,
    choose: impl Fn(Option<String>) + Clone + 'static,
) -> NodeHandle {
    let entries = Memo::new(move || {
        let mut entries = vec![(None, SYSTEM_DEFAULT.to_owned())];
        entries.extend(listed.get().into_iter().map(|d| (Some(d.id), d.name)));
        entries
    });
    rsx! {
        div { class: "cmenu",
            for (id, name) in entries.get() {
                div { key: id.clone().unwrap_or_default(), class: "cmenu",
                    {device_entry(__scope, id.clone(), name.clone(), chosen, choose.clone())}
                }
            }
        }
    }
}

/// One device in a device list.
fn device_entry(
    __scope: &mut RenderScope,
    id: Option<String>,
    name: String,
    chosen: Memo<Option<String>>,
    choose: impl Fn(Option<String>) + 'static,
) -> NodeHandle {
    let mine = id.clone();
    let ticked = Memo::new(move || chosen.get() == mine);
    rsx! {
        button {
            class: {move || if ticked.get() { "rinch-dropdown-menu__item cmenu-item pick" } else { "rinch-dropdown-menu__item cmenu-item" }},
            role: "menuitemradio",
            onclick: move || choose(id.clone()),
            span { class: "cmenu-x", {move || if ticked.get() { "\u{2713}" } else { "" }} }
            span { {name} }
        }
    }
}

/// Leave, and where one may end the call, ▾ with Leave and End for
/// everyone.
fn leave_button(__scope: &mut RenderScope, screen: Screen, act: OnAct) -> NodeHandle {
    let open = Signal::new(false);
    let may_end = Memo::new(move || {
        screen.powers.get().end
            && !screen
                .ui
                .live
                .with(|l| l.as_ref().is_some_and(|l| l.direct))
    });
    let (leave, leave_item, end) = (act.clone(), act.clone(), act);
    rsx! {
        div { class: "cctl-leave-at",
            if may_end.get() {
                DropdownMenu {
                    opened_fn: move || open.get(),
                    on_close: move || open.set(false),
                    position: "top-end",
                    width: "220px",
                    DropdownMenuTarget {
                        button {
                            class: "cctl leave",
                            aria-haspopup: "menu",
                            onclick: move || open.update(|o| *o = !*o),
                            {icon(__scope, Icon::HangUp)}
                            span { "Leave" }
                            span { class: "cctl-chev-in", "\u{25be}" }
                        }
                    }
                    DropdownMenuDropdown {
                        div { class: "cmenu", role: "menu",
                            button {
                                class: "rinch-dropdown-menu__item cmenu-item",
                                role: "menuitem",
                                onclick: { let leave = leave_item.clone(); move || { open.set(false); leave(Act::Leave) } },
                                "Leave"
                            }
                            button {
                                class: "rinch-dropdown-menu__item cmenu-item",
                                role: "menuitem",
                                onclick: { let end = end.clone(); move || { open.set(false); end(Act::EndForEveryone) } },
                                "End for everyone"
                            }
                        }
                    }
                }
            } else {
                button {
                    class: "cctl leave",
                    onclick: { let leave = leave.clone(); move || leave(Act::Leave) },
                    {icon(__scope, Icon::HangUp)}
                    span { "Leave" }
                }
            }
        }
    }
}

pub const CSS: &str = r#"
.cctl-bar { display: flex; align-items: center; gap: 8px; padding: 10px 16px 14px; }
.cctl-fill { flex: 1; }
.cctl-clock { width: 120px; flex: none; color: #949aa6; font-size: 12.5px; white-space: nowrap; }
.cctl { height: 40px; min-width: 44px; border: 0; border-radius: 20px; background: var(--stage-control); color: var(--on-stage-control); display: inline-flex; align-items: center; justify-content: center; gap: 6px; padding: 0 12px; font: inherit; font-size: 13px; cursor: pointer; }
.cctl.off { background: var(--on-stage-control); color: #16181d; }
.cctl.on { background: var(--accent); color: #fff; }
.cctl.leave { background: var(--stop); color: #fff; font-weight: 600; padding: 0 18px; }
.cctl svg { width: 15px; height: 15px; }
div.cctl { padding: 0 4px 0 6px; gap: 0; cursor: default; }
.cctl-main, .cctl-chev { height: 40px; border: 0; background: transparent; color: inherit; font: inherit; cursor: pointer; display: flex; align-items: center; justify-content: center; }
.cctl-main { padding: 0 4px 0 6px; }
.cctl-chev { padding: 0 6px 0 2px; font-size: 10px; opacity: .7; }
.cctl-chev-in { font-size: 10px; opacity: .8; margin-left: -2px; }
.cctl-icon { align-items: center; }
.cctl-opening, .cctl-none { margin-left: 6px; font-size: 12px; opacity: .8; white-space: nowrap; }
.cctl button:disabled, button.cctl:disabled { opacity: .5; cursor: default; }
.cctl-leave-at { display: flex; }
"#;
