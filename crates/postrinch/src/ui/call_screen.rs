//! The call screen, after the calls mockup's "Voice call", "Video, grid",
//! "Video, many: speaker" and "Screen share"
//! (`design/mockups/ofscp-calls.html`): in the
//! call's place, under its header, the dark stage with everyone on it,
//! what the call says about one's own camera and changes, and the
//! controls (`call_controls.rs`). One's own connection dropping fades the
//! stage under a banner: "Connection lost" while it comes back, and
//! "Couldn't rejoin" with Rejoin once it gave up ("Your connection
//! drops", "Couldn't rejoin"; `call_rejoin.rs`).
//!
//! It shows the window's [`CallUi`] and hands what the person does to an
//! [`OnAct`], so a test shows it in any state with no call behind it.

use postrinch_commands::CallPowers;
use rinch::prelude::*;

use crate::call_act::{Act, OnAct};
use crate::call_stage::{Layout, Stage, stage};
use crate::call_ui::{CallUi, Lost};
use crate::state::State;
use crate::ui::call_controls::call_controls;
use crate::ui::call_shared::call_shared;
use crate::ui::call_tile::call_tile;

/// What the parts of the screen read.
#[derive(Clone, Copy)]
pub struct Screen {
    pub state: State,
    pub ui: CallUi,
    /// The stage as laid out, once the call is joined.
    pub stage: Memo<Option<Stage>>,
    /// What one may do as a moderator here.
    pub powers: Memo<CallPowers>,
    /// The group's owner, whom no moderator's action targets (§9.6).
    pub owner: Memo<Option<String>>,
    /// The account in the call.
    pub account: Memo<String>,
    /// The call's place, as its clock names it.
    pub name: Memo<String>,
}

impl Screen {
    /// Read the stage as laid out.
    pub fn with_stage<R>(self, read: impl FnOnce(&Option<Stage>) -> R) -> R {
        read(&self.stage.get())
    }
}

#[component]
pub fn call_screen(state: State, act: OnAct) -> NodeHandle {
    let ui = state.social.call;
    let place = Memo::new(move || state.social.shown_place());
    let direct = Memo::new(move || ui.live.with(|l| l.as_ref().is_some_and(|l| l.direct)));
    let account = Memo::new(move || {
        (ui.live
            .with(|l| l.as_ref().map(|l| l.place.account.clone())))
        .unwrap_or_default()
    });
    let name = Memo::new(move || {
        let Some(info) = place.get() else {
            return String::new();
        };
        if direct.get() {
            state.person_name(&account.get(), &info.name)
        } else {
            postrinch_model::name_for_window(&info.name)
        }
    });
    let screen = Screen {
        state,
        ui,
        stage: Memo::new(move || {
            let choices = ui.choices.get();
            ui.view.with(|v| v.as_ref().map(|v| stage(v, &choices)))
        }),
        powers: Memo::new(move || place.get().map(|p| p.call_powers).unwrap_or_default()),
        owner: Memo::new(move || place.get().and_then(|p| p.group_owner)),
        account,
        name,
    };
    let waiting = Memo::new(move || {
        let calling =
            direct.get() && screen.with_stage(|s| s.as_ref().is_none_or(|s| s.tiles.len() < 2));
        match screen.with_stage(Option::is_some) {
            false if direct.get() => Some(format!("Calling {}\u{2026}", name.get())),
            false => Some("Joining the call\u{2026}".to_owned()),
            true if calling => Some(format!("Calling {}\u{2026}", name.get())),
            true => None,
        }
    });
    let layout = Memo::new(move || screen.with_stage(|s| s.as_ref().map(|s| s.layout)));
    let said = Memo::new(move || said(ui));
    let lost = Memo::new(move || ui.live.with(|l| l.as_ref().and_then(|l| l.lost.clone())));
    let down = Memo::new(move || ui.view.with(|v| v.as_ref().is_some_and(|v| v.down)));
    // Coming back: on its own while the line is down, or as Rejoin asked.
    let coming_back = Memo::new(move || match lost.get() {
        Some(Lost::Rejoining) => true,
        Some(Lost::Failed(_)) => false,
        None => down.get(),
    });
    let failed = Memo::new(move || match lost.get() {
        Some(Lost::Failed(why)) => Some(why),
        _ => None,
    });
    let faded = Memo::new(move || coming_back.get() || failed.get().is_some());
    let dismiss = act.clone();
    let rejoin = act.clone();
    let (tiles_act, controls_act) = (act.clone(), act);
    rsx! {
        div { class: "cstage",
            for line in said.get() {
                div { key: line.clone(), class: "cstage-banner", role: "status",
                    span { {line.clone()} }
                    button {
                        class: "cstage-x",
                        title: "Dismiss",
                        onclick: { let dismiss = dismiss.clone(); move || dismiss(Act::Dismiss) },
                        "\u{d7}"
                    }
                }
            }
            if coming_back.get() {
                div { class: "cstage-banner cstage-lost", role: "status",
                    span { b { "Connection lost." } " Reconnecting to the call\u{2026}" }
                }
            }
            for why in failed.get() {
                div { key: why.clone(), class: "cstage-banner cstage-lost", role: "alert",
                    span { b { "Couldn't rejoin the call." } {format!(" {why}")} }
                    button {
                        class: "social-btn filled cstage-rejoin",
                        onclick: { let rejoin = rejoin.clone(); move || rejoin(Act::Rejoin) },
                        "Rejoin"
                    }
                }
            }
            for words in waiting.get() {
                div { key: words.clone(), class: "cstage-wait", {words.clone()} }
            }
            if waiting.get().is_none() {
                {tiles(__scope, screen, layout, faded, tiles_act.clone())}
            }
            {call_controls(__scope, screen, controls_act.clone())}
        }
    }
}

/// What the stage's banner says: the call's notices and the host's last
/// refusal, as one line each.
fn said(ui: CallUi) -> Vec<String> {
    let mut lines: Vec<String> = ui.view.with(|v| {
        v.as_ref()
            .map(|v| v.notices.iter().map(crate::call_words::notice).collect())
            .unwrap_or_default()
    });
    if let Some(refused) = ui.refused.get() {
        lines.push(refused);
    }
    lines.dedup();
    lines
}

/// Everyone, laid out: a grid for voice and few cameras, the speaker and
/// a strip past that, and a shared screen with everyone in the strip.
fn tiles(
    __scope: &mut RenderScope,
    screen: Screen,
    layout: Memo<Option<Layout>>,
    faded: Memo<bool>,
    act: OnAct,
) -> NodeHandle {
    let keys =
        Memo::new(move || screen.with_stage(|s| s.as_ref().map(Stage::keys).unwrap_or_default()));
    let focus = Memo::new(move || screen.with_stage(|s| s.as_ref().and_then(|s| s.focus.clone())));
    let strip = Memo::new(move || {
        screen.with_stage(|s| s.as_ref().map(|s| s.strip.clone()).unwrap_or_default())
    });
    let more =
        Memo::new(move || screen.with_stage(|s| s.as_ref().map(|s| s.more.len()).unwrap_or(0)));
    let columns =
        Memo::new(move || screen.with_stage(|s| s.as_ref().map_or(1, |s| s.columns.max(1))));
    let (grid_act, focus_act, strip_act) = (act.clone(), act.clone(), act.clone());
    let share_act = act;
    rsx! {
        div { class: {move || if faded.get() { "cstage-tiles faded" } else { "cstage-tiles" }},
            match layout.get() {
                Some(Layout::Share) => div { class: "cspk",
                    div { class: "cspk-focus", {call_shared(__scope, screen)} }
                    div { class: "cstrip",
                        for key in strip.get() {
                            div { key: key.clone(), class: "cstrip-one",
                                {call_tile(__scope, screen, key.clone(), true, share_act.clone())}
                            }
                        }
                        if more.get() > 0 {
                            {crate::ui::call_tile::more_tile(__scope, screen)}
                        }
                    }
                },
                Some(Layout::Speaker) => div { class: "cspk",
                    for key in focus.get() {
                        div { key: key.clone(), class: "cspk-focus",
                            {call_tile(__scope, screen, key.clone(), false, focus_act.clone())}
                        }
                    }
                    div { class: "cstrip",
                        for key in strip.get() {
                            div { key: key.clone(), class: "cstrip-one",
                                {call_tile(__scope, screen, key.clone(), true, strip_act.clone())}
                            }
                        }
                        if more.get() > 0 {
                            {crate::ui::call_tile::more_tile(__scope, screen)}
                        }
                    }
                },
                Some(shown) => div {
                    class: {if shown == Layout::Voice { "ctiles voice" } else { "ctiles grid" }},
                    style: {move || grid_style(shown, columns.get(), keys.get().len())},
                    for key in keys.get() {
                        div { key: key.clone(), class: "ctiles-one",
                            {call_tile(__scope, screen, key.clone(), false, grid_act.clone())}
                        }
                    }
                },
                None => "",
            }
        }
    }
}

/// The grid's columns and rows: fixed tiles for voice, the stage shared
/// evenly for video.
fn grid_style(layout: Layout, columns: usize, n: usize) -> String {
    let rows = n.div_ceil(columns).max(1);
    match layout {
        // Rows of the tiles' own height, packed in the middle.
        Layout::Voice => {
            format!(
                "grid-template-columns: repeat({columns}, 180px); grid-template-rows: repeat({rows}, 180px);"
            )
        }
        _ => {
            format!(
                "grid-template-columns: repeat({columns}, minmax(0, 1fr)); grid-template-rows: repeat({rows}, minmax(0, 1fr));"
            )
        }
    }
}

pub const CSS: &str = r#"
.cstage { flex: 1; min-height: 0; display: flex; flex-direction: column; position: relative; background: var(--stage); color: var(--on-stage); }
.cstage-banner { display: flex; align-items: center; gap: 10px; padding: 8px 16px; background: var(--warn-bg); border-bottom: 1px solid var(--warn-line); font-size: 13px; color: var(--ink); }
.cstage-banner span { flex: 1; }
.cstage-x { border: 0; background: transparent; color: var(--muted); font: inherit; font-size: 16px; line-height: 1; cursor: pointer; padding: 2px 6px; border-radius: 4px; }
.cstage-x:hover { background: var(--hover); color: var(--ink); }
.cstage-wait { flex: 1; display: flex; align-items: center; justify-content: center; font-size: 14px; color: var(--on-stage); }
.cstage-tiles { flex: 1; min-height: 0; display: flex; flex-direction: column; }
.cstage-tiles.faded { opacity: .45; }
.cstage-rejoin { height: 28px; }
.ctiles { flex: 1; min-height: 0; display: grid; gap: 8px; padding: 12px; align-content: center; }
.ctiles.voice { flex: none; margin: auto; gap: 18px; }
.ctiles-one, .cspk-focus, .cstrip-one { display: flex; min-width: 0; min-height: 0; }
.cspk { flex: 1; min-height: 0; display: flex; flex-direction: column; gap: 8px; padding: 12px; }
.cspk-focus { flex: 1; }
.cstrip { height: 96px; flex: none; display: flex; gap: 8px; justify-content: center; }
.cstrip-one { width: 150px; }
"#;
