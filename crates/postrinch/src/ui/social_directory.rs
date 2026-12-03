//! All channels, after the Joining mockup: the banner for a group just
//! joined, then every group the accounts know with where the person stands
//! (Join, Ask to join, or what there is to say), ✎ on hover for those the
//! person is in, or is kept as in, which opens the group's panel, and the
//! channels of each to open and follow. A group left or removed goes, and
//! a banner says so once.

use postrinch_commands::{SocialDirectoryGroup, SocialPlaceInfo};
use postrinch_model::name_for_window;
use rinch::prelude::*;

use crate::social_directory::{
    GroupAt, Stand, banner, filtered, group_mark, group_name, group_sub, stand, way_out,
};
use crate::social_shown::place_glyph;
use crate::social_ui::place_ref;
use crate::state::State;
use crate::ui::social_ask::ask_note;
use crate::ui::social_sidebar::square;

#[component]
pub fn social_directory(state: State) -> NodeHandle {
    let ui = state.social.join;
    let groups = Memo::new(move || ui.groups.get().unwrap_or_default());
    let shown = Memo::new(move || ui.filter.with(|f| filtered(&groups.get(), f)));
    let listed = Memo::new(move || shown.get().iter().map(GroupAt::of).collect::<Vec<_>>());
    let several = Memo::new(move || ui.accounts.with(|a| a.len() > 1));
    // What to say in place of groups; nothing until they are first loaded.
    let empty = Memo::new(move || {
        let loaded = ui.groups.with(Option::is_some);
        if !loaded || !shown.get().is_empty() {
            ""
        } else if !groups.get().is_empty() {
            "No group or channel matches."
        } else if ui.accounts.with(Vec::is_empty) {
            "Add a groups and messages account in Settings \u{203a} Accounts to join groups."
        } else {
            "Your accounts are in no groups yet. Join one with a link."
        }
    });
    rsx! {
        div { class: "social-view sdir",
            {joined_banner(__scope, state)}
            {farewell_banner(__scope, state)}
            div { class: "sdir-scroll",
                p {
                    class: "sdir-empty",
                    style: {move || if empty.get().is_empty() { "display: none" } else { "" }},
                    {move || empty.get()}
                }
                for at in listed.get() {
                    // One row for as long as the group is listed, so that a
                    // sync doesn't build anew the note being written in it.
                    div { key: format!("{}|{}", at.account, at.uri),
                        {group_item(__scope, state, at.clone(), shown, several)}
                    }
                }
            }
        }
    }
}

/// A group: its row, the note to its managers, and its channels.
#[component]
fn group_item(
    state: State,
    at: GroupAt,
    shown: Memo<Vec<SocialDirectoryGroup>>,
    several: Memo<bool>,
) -> NodeHandle {
    let of = at.clone();
    let group = Memo::new(move || {
        let mut groups = shown.get().into_iter();
        groups.find(|g| of.is(&g.account, &g.uri))
    });
    let ask = Memo::new(move || group.get().as_ref().map(stand) == Some(Stand::Ask));
    let note = ask_note(__scope, state, &at, ask);
    rsx! {
        div { class: "sdir-item",
            // Keyed on all the row and the channels say; its count of
            // requests follows in place.
            for group in group.get() {
                div { key: group_key(group), {group_row(__scope, state, group.clone(), several)} }
            }
            {note}
            for group in group.get() {
                div { key: group_key(group),
                    {group.channels.iter().map(|c| channel_row(__scope, state, c.clone())).collect::<Vec<_>>()}
                }
            }
            div { class: "sdir-sep" }
        }
    }
}

/// All that a group's row and its channels' rows show.
fn group_key(group: &SocialDirectoryGroup) -> String {
    let channels: Vec<String> = group
        .channels
        .iter()
        .map(|c| {
            format!(
                "{}|{}|{}|{}",
                c.place.id,
                c.name,
                c.place.followed,
                place_glyph(c)
            )
        })
        .collect();
    format!(
        "{}|{}|{}|{:?}|{}",
        group.account,
        group.uri,
        group.name,
        group.standing,
        channels.join("|")
    )
}

#[component]
fn group_row(state: State, group: SocialDirectoryGroup, several: Memo<bool>) -> NodeHandle {
    let ui = state.social.join;
    let at = GroupAt::of(&group);
    let (counted, described) = (at.clone(), group.clone());
    let sub = Memo::new(move || {
        let asking = ui.asking.with(|a| a.get(&counted).copied().unwrap_or(0));
        group_sub(&described, asking, several.get())
    });
    let name = group_name(&group);
    let edit = way_out(&group).is_some().then(|| {
        let (pressed_of, toggles) = (at.clone(), at.clone());
        let pressed = Memo::new(move || ui.invites.is_of(&pressed_of));
        let label = format!("{name}: this group");
        rsx! {
            button {
                class: {move || if pressed.get() { "sdir-edit pressed" } else { "sdir-edit" }},
                title: "This group",
                aria-label: label,
                aria-pressed: {move || if pressed.get() { "true" } else { "false" }},
                onclick: move || state.toggle_group_panel(&toggles),
                "\u{270e}"
            }
        }
    });
    let mark = square(__scope, &group_mark(&group), "sdir-square");
    let standing = standing(__scope, state, &at, stand(&group));
    rsx! {
        div { class: "sdir-group",
            {mark}
            div { class: "sdir-names",
                div { class: "sdir-name", span { {name.clone()} } {edit} }
                div { class: "sdir-sub", {move || sub.get()} }
            }
            div { class: "sdir-stand", {standing} }
        }
    }
}

/// What stands at the right of a group: the one thing to do, or to say.
fn standing(__scope: &mut RenderScope, state: State, at: &GroupAt, stand: Stand) -> NodeHandle {
    match stand {
        Stand::Role(role) => rsx! { span { class: "sdir-pill", {role} } },
        Stand::Unconfirmed => rsx! { span { class: "sdir-pill unsure", "Not confirmed" } },
        Stand::Said(said) => rsx! { span { {said} } },
        Stand::Join => join_button(__scope, state, at),
        Stand::Ask => ask_button(__scope, state, at),
    }
}

fn join_button(__scope: &mut RenderScope, state: State, at: &GroupAt) -> NodeHandle {
    let (waits_for, joins) = (at.clone(), at.clone());
    let busy = Memo::new(move || state.social.join.busy.with(|b| b.contains(&waits_for)));
    rsx! {
        button {
            class: "social-btn filled",
            disabled: {move || busy.get()},
            onclick: move || state.join_social_group(&joins, None),
            "Join"
        }
    }
}

/// Opens the note, and gives way to it. A request still on its way, its
/// note closed, is not asked again.
fn ask_button(__scope: &mut RenderScope, state: State, at: &GroupAt) -> NodeHandle {
    let ui = state.social.join;
    let (waits_for, noted, opens) = (at.clone(), at.clone(), at.clone());
    let busy = Memo::new(move || ui.busy.with(|b| b.contains(&waits_for)));
    let open = Memo::new(move || ui.notes.with(|n| n.contains_key(&noted)));
    rsx! {
        button {
            class: "social-btn",
            style: {move || if open.get() { "display: none" } else { "" }},
            disabled: {move || busy.get()},
            onclick: move || state.open_ask(&opens),
            "Ask to join"
        }
    }
}

/// A channel: its name opens it, Follow follows it.
fn channel_row(__scope: &mut RenderScope, state: State, channel: SocialPlaceInfo) -> NodeHandle {
    let r = place_ref(&channel);
    let followed = channel.place.followed;
    let (glyph, name) = (place_glyph(&channel), name_for_window(&channel.name));
    rsx! {
        div { class: "sdir-channel",
            div { class: "sdir-open", role: "button", onclick: move || state.open_directory_channel(r.clone()),
                span { class: "social-glyph", {glyph} }
                span { class: "name-text", {name} }
            }
            button {
                class: if followed { "sdir-follow on" } else { "sdir-follow" },
                aria-pressed: if followed { "true" } else { "false" },
                onclick: move || state.follow_social_place(&channel),
                {if followed { "Following \u{2713}" } else { "Follow" }}
            }
        }
    }
}

/// "You joined …", with the channel to open and views to add it to.
fn joined_banner(__scope: &mut RenderScope, state: State) -> NodeHandle {
    let ui = state.social.join;
    let said = Memo::new(move || {
        let landed = ui.landed.get()?;
        ui.groups
            .with(|g| Some(banner(&landed, g.as_deref().unwrap_or_default())))
    });
    rsx! {
        div {
            for banner in said.get() {
                div { key: format!("{banner:?}"), class: "sdir-banner", role: "status",
                    span { class: "sdir-said",
                        "You joined "
                        b { {banner.name.clone().unwrap_or_else(|| "a group".to_owned())} }
                        {banner.rest.clone()}
                    }
                    {add_menu(__scope, state)}
                    {open_button(__scope, state, banner.open.clone())}
                }
            }
        }
    }
}

/// What became of the group left or removed last, once.
fn farewell_banner(__scope: &mut RenderScope, state: State) -> NodeHandle {
    let farewell = state.social.join.leave.farewell;
    rsx! {
        div {
            for said in farewell.get() {
                div { key: said.clone(), class: "sdir-banner", role: "status",
                    span { class: "sdir-said", {said.clone()} }
                }
            }
        }
    }
}

fn open_button(
    __scope: &mut RenderScope,
    state: State,
    open: Option<(postrinch_store::PlaceRef, String)>,
) -> Option<NodeHandle> {
    let (place, name) = open?;
    let label = format!("Open {name}");
    Some(rsx! {
        button {
            class: "social-btn filled",
            onclick: move || state.open_directory_channel(place.clone()),
            {label}
        }
    })
}

/// "Add to a view…": a new view of the group, or one of the person's, in
/// the view panel to save.
#[component]
fn add_menu(state: State) -> NodeHandle {
    let open = state.social.join.adding;
    // The person's own views, by id and name, and first a new one.
    let choices = Memo::new(move || {
        let own = state.social.views.with(|views| {
            views
                .iter()
                .filter(|v| v.built_in.is_none())
                .map(|v| (Some(v.view.id.clone()), v.view.name.clone()))
                .collect::<Vec<_>>()
        });
        std::iter::once((None, "A new view".to_owned()))
            .chain(own)
            .collect::<Vec<_>>()
    });
    rsx! {
        DropdownMenu {
            opened_fn: move || open.get(),
            on_close: move || open.set(false),
            position: "bottom-end",
            width: "220px",
            DropdownMenuTarget {
                button {
                    class: "social-btn",
                    aria-haspopup: "menu",
                    aria-expanded: {move || if open.get() { "true" } else { "false" }},
                    onclick: move || open.update(|o| *o = !*o),
                    "Add to a view\u{2026}"
                }
            }
            DropdownMenuDropdown {
                div { class: "order-menu", role: "menu", aria-label: "Add to a view",
                    for (id, name) in choices.get() {
                        button {
                            key: format!("{id:?}|{name}"),
                            class: "rinch-dropdown-menu__item order-choice",
                            role: "menuitem",
                            onclick: {
                                let id = id.clone();
                                move || state.add_landed_to_view(id.as_deref())
                            },
                            span { class: "rinch-dropdown-menu__item-label", {name.clone()} }
                        }
                    }
                }
            }
        }
    }
}

pub const CSS: &str = r#"
.sdir { display: flex; flex-direction: column; }
.sdir-scroll { flex: 1; min-height: 0; overflow-y: auto; padding: 4px 0; }
.sdir-empty { margin: 0; padding: 16px 14px; color: var(--muted); font-size: 13px; }
.sdir-group { display: flex; align-items: center; gap: 10px; padding: 10px 14px 6px; }
.sdir-square {
    width: 34px; height: 34px; flex-shrink: 0; border-radius: 7px;
    display: flex; align-items: center; justify-content: center;
    color: #fff; font-size: 13px; font-weight: 700;
}
.sdir-names { flex: 1; min-width: 0; }
.sdir-name { display: flex; align-items: center; font-weight: 600; }
.sdir-sub { color: var(--muted); font-size: 12.5px; }
.sdir-edit {
    visibility: hidden; padding: 0 6px; border: 0; border-radius: 4px; background: transparent;
    color: var(--muted); font: inherit; font-size: 13px; line-height: 18px; cursor: pointer;
}
.sdir-group:hover .sdir-edit, .sdir-edit.pressed, .sdir-edit:focus { visibility: visible; }
.sdir-edit:hover { background: var(--hover); color: var(--ink); }
.sdir-stand { flex-shrink: 0; display: flex; align-items: center; gap: 8px; color: var(--muted); font-size: 12.5px; }
.sdir-pill { padding: 0 8px; border-radius: 9px; background: var(--hover); color: var(--ink-2); font-size: 11.5px; white-space: nowrap; }
.sdir-pill.unsure { border: 1px solid var(--warn-line); background: var(--warn-bg); color: var(--trouble); }
.social-btn:disabled { opacity: 0.5; cursor: default; }
.sdir-channel { display: flex; align-items: center; padding: 0 14px 0 58px; border-radius: 6px; font-size: 13.5px; }
.sdir-channel:hover { background: var(--row-hover); }
.sdir-open { flex: 1; min-width: 0; display: flex; align-items: center; gap: 8px; padding: 4px 0; cursor: pointer; }
.sdir-follow { padding: 4px 0 4px 8px; border: 0; background: transparent; color: var(--accent); font: inherit; font-size: 12px; cursor: pointer; }
.sdir-follow.on { color: var(--muted); }
.sdir-follow:hover { text-decoration: underline; }
.sdir-sep { height: 1px; margin: 6px 14px; background: var(--line-soft); }
.sdir-banner {
    display: flex; align-items: center; gap: 10px; margin: 10px 14px 0; padding: 8px 12px;
    border-radius: 8px; background: var(--accent-tint); color: var(--accent-ink); font-size: 12.5px;
}
.sdir-said { flex: 1; min-width: 0; }
.sdir-filter { width: 170px; flex-shrink: 0; }
.sdir-filter .rinch-text-input__input { padding: 0 8px; font-size: 12px; }
"#;
