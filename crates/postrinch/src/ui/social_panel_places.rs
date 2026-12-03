//! The view panel's Places, after the Social mockup: a chip for each group
//! (every channel, now and later) and each place in the view, from any
//! account on any provider, with how it tells the person of new messages
//! (🔔 ▾, changed at once: notices belong to the place or group, and a
//! private conversation is heard or muted on this computer) and ✕ to take
//! it out of the view; then a box that finds the groups and places known
//! as they are typed, each added by a click. It looks as Mail's choosers do
//! (chooser.rs).

use postrinch_commands::{SocialGroupInfo, SocialPlaceInfo};
use postrinch_model::{name_for_window, plain_name};
use postrinch_store::{GroupRef, Notices, PlaceKind, PlaceRef};
use rinch::prelude::*;

use crate::social_shown::{
    account_domain, as_account, muted_choices, muted_name, notices_choices, notices_name,
    place_glyph, place_provider, several_accounts,
};
use crate::social_ui::{Choices, is_place, place_ref};
use crate::state::State;
use crate::ui::social_panel::read;

/// A group or a place, as a view names it.
#[derive(Debug, Clone, PartialEq)]
enum Chosen {
    Group(GroupRef),
    Place(PlaceRef),
}

/// How a chip's place or group tells the person of new messages.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Bell {
    /// A channel's or group's notices (§10.2): `None` is its group's, or
    /// the provider's default.
    Notices(Option<Notices>),
    /// A private conversation, muted on this computer or not.
    Muted(bool),
}

/// A chip or an offer: what it names and what it says.
#[derive(Debug, Clone, PartialEq)]
struct Shown {
    chosen: Chosen,
    /// Said faintly before the name: a channel's group.
    before: String,
    name: String,
    /// Said small after it: where it is, or what a group brings.
    detail: String,
    /// How it tells the person of new messages, once it is known.
    bell: Option<Bell>,
}

fn group_shown(info: &SocialGroupInfo) -> Shown {
    Shown {
        chosen: Chosen::Group(GroupRef {
            account: info.group.account.clone(),
            uri: info.group.uri.clone(),
        }),
        before: String::new(),
        name: name_for_window(&info.name),
        detail: "every channel".to_owned(),
        bell: Some(Bell::Notices(info.group.notices)),
    }
}

fn place_shown(info: &SocialPlaceInfo) -> Shown {
    let bell = match info.place.kind {
        PlaceKind::Channel => Bell::Notices(info.place.notices),
        PlaceKind::Conversation => Bell::Muted(info.place.muted),
    };
    Shown {
        chosen: Chosen::Place(place_ref(info)),
        before: info
            .group_name
            .as_ref()
            .map(|g| format!("{} \u{203a} ", name_for_window(g)))
            .unwrap_or_default(),
        name: format!("{} {}", place_glyph(info), name_for_window(&info.name)),
        detail: place_provider(info),
        bell: Some(bell),
    }
}

/// The view's groups and places, as the chips show them: as known, or by
/// what the view saved until what is known is loaded.
fn chips(edit_groups: &[GroupRef], edit_places: &[PlaceRef], choices: &Choices) -> Vec<Shown> {
    let groups = edit_groups.iter().map(|g| {
        choices
            .groups
            .iter()
            .find(|i| i.group.uri == g.uri && i.group.account.eq_ignore_ascii_case(&g.account))
            .map(group_shown)
            .unwrap_or_else(|| Shown {
                chosen: Chosen::Group(g.clone()),
                before: String::new(),
                name: g.uri.clone(),
                detail: account_domain(&g.account),
                bell: None,
            })
    });
    let places = edit_places.iter().map(|p| {
        choices
            .places
            .iter()
            .find(|i| is_place(i, p))
            .map(place_shown)
            .unwrap_or_else(|| Shown {
                chosen: Chosen::Place(p.clone()),
                before: String::new(),
                name: p.id.clone(),
                detail: account_domain(&p.account),
                bell: None,
            })
    });
    with_accounts(groups.chain(places).collect(), choices)
}

/// Where the groups and places known are several accounts', each says
/// whose it is: two accounts in one group see the same channels.
fn with_accounts(mut shown: Vec<Shown>, choices: &Choices) -> Vec<Shown> {
    let accounts = (choices.groups.iter().map(|g| g.group.account.as_str()))
        .chain(choices.places.iter().map(|p| p.place.account.as_str()));
    if !several_accounts(accounts) {
        return shown;
    }
    for s in &mut shown {
        let account = match &s.chosen {
            Chosen::Group(g) => &g.account,
            Chosen::Place(p) => &p.account,
        };
        s.detail = format!("{} \u{b7} {}", s.detail, as_account(account));
    }
    shown
}

/// What the box offers: the groups and places known that the view has not,
/// matching what is typed (in their names, groups, providers or accounts); none
/// until something is.
fn offers(
    edit_groups: &[GroupRef],
    edit_places: &[PlaceRef],
    choices: &Choices,
    typed: &str,
) -> Vec<Shown> {
    // A name pasted from the window brings its isolates: read it plainly too.
    let typed = plain_name(typed.trim()).to_lowercase();
    if typed.is_empty() {
        return Vec::new();
    }
    // Matched as read: the isolates round each name are taken out, or
    // "# gen" would not find "general" isolated (U+2068 … U+2069).
    let matches = |s: &Shown| {
        [&s.before, &s.name, &s.detail]
            .iter()
            .any(|t| plain_name(t).to_lowercase().contains(&typed))
    };
    let groups = choices
        .groups
        .iter()
        .filter(|i| {
            !edit_groups
                .iter()
                .any(|g| g.uri == i.group.uri && g.account.eq_ignore_ascii_case(&i.group.account))
        })
        .map(|i| {
            let mut shown = group_shown(i);
            shown.detail = format!("every channel \u{b7} {}", i.group.provider);
            shown
        });
    let places = choices
        .places
        .iter()
        .filter(|i| !edit_places.iter().any(|p| is_place(i, p)))
        .map(place_shown);
    let all = with_accounts(groups.chain(places).collect(), choices);
    all.into_iter().filter(matches).collect()
}

/// Places: the chips, then the box that finds more.
pub fn places_field(__scope: &mut RenderScope, state: State) -> NodeHandle {
    let find = Signal::new(String::new());
    let shown = Memo::new(move || {
        let choices = state.social.choices.get();
        read(state, |e| chips(&e.draft.groups, &e.draft.places, &choices))
    });
    let offered = Memo::new(move || {
        let choices = state.social.choices.get();
        let typed = find.get();
        read(state, |e| {
            offers(&e.draft.groups, &e.draft.places, &choices, &typed)
        })
    });
    rsx! {
        div { class: "panel-field chooser",
            span { class: "panel-name", "Places" }
            div { class: "chooser-body",
                div {
                    class: "chooser-chips",
                    style: {move || if shown.get().is_empty() { "display: none" } else { "" }},
                    for chip in shown.get() {
                        span { key: format!("{chip:?}"), class: "chip-slot",
                            {chip_of(__scope, state, chip.clone())}
                        }
                    }
                }
                TextInput {
                    spellcheck: false,
                    size: "sm",
                    placeholder: "Add a group, channel or person",
                    value_fn: move || find.get(),
                    oninput: move |v: String| find.set(v),
                }
                div {
                    class: "chooser-list",
                    style: {move || if offered.get().is_empty() { "display: none" } else { "" }},
                    for offer in offered.get() {
                        div { key: format!("{offer:?}"),
                            {offer_row(__scope, state, offer.clone(), find)}
                        }
                    }
                }
                p { class: "splace-hint", "\u{1f514} \u{25be} is the place\u{2019}s own, the same in every view. It changes at once, and Undo changes leaves it." }
            }
        }
    }
}

/// A chip: its name, where it is and its notices, and ✕.
fn chip_of(__scope: &mut RenderScope, state: State, chip: Shown) -> NodeHandle {
    let notices = chip
        .bell
        .map(|now| bell_menu(__scope, state, chip.chosen.clone(), now));
    let take_off = chip.chosen.clone();
    let label = format!("Take {}{} out of the view", chip.before, chip.name);
    let title = label.clone();
    let small = if notices.is_some() {
        format!("{} \u{b7}", chip.detail)
    } else {
        chip.detail.clone()
    };
    rsx! {
        span { class: "chooser-chip has splace",
            span { class: "splace-name", {format!("{}{}", chip.before, chip.name)} }
            small { {small} }
            {notices}
            button {
                class: "chooser-x",
                title: title.clone(),
                aria-label: label.clone(),
                onclick: move || state.change_social_edit(|e| match &take_off {
                    Chosen::Group(g) => e.remove_group(g),
                    Chosen::Place(p) => e.remove_place(p),
                }),
                "\u{d7}"
            }
        }
    }
}

/// 🔔 ▾ on a chip: how the channel or group tells the person of new
/// messages, or whether the conversation is muted, changed at once.
fn bell_menu(__scope: &mut RenderScope, state: State, chosen: Chosen, now: Bell) -> NodeHandle {
    // Known by its place, so Escape is the open menu's (keys.rs).
    let bell = state.social.bell;
    let of = format!("{chosen:?}");
    let open = {
        let of = of.clone();
        Memo::new(move || bell.with(|b| b.as_ref() == Some(&of)))
    };
    let (said, choices): (&str, Vec<(Bell, &str)>) = match now {
        Bell::Notices(value) => {
            let of_group = matches!(chosen, Chosen::Group(_));
            let choices = notices_choices(of_group)
                .into_iter()
                .map(|(v, name)| (Bell::Notices(v), name))
                .collect();
            (notices_name(value, of_group), choices)
        }
        Bell::Muted(muted) => {
            let choices = muted_choices()
                .into_iter()
                .map(|(m, name)| (Bell::Muted(m), name))
                .collect();
            (muted_name(muted), choices)
        }
    };
    let items: Vec<NodeHandle> = choices
        .into_iter()
        .map(|(value, name)| {
            let chosen = chosen.clone();
            let on = value == now;
            rsx! {
                button {
                    class: if on { "rinch-dropdown-menu__item order-choice on" } else { "rinch-dropdown-menu__item order-choice" },
                    role: "menuitemradio",
                    aria-checked: if on { "true" } else { "false" },
                    onclick: move || {
                        bell.set(None);
                        match (&chosen, value) {
                            (Chosen::Group(g), Bell::Notices(v)) => state.set_group_notices(g, v),
                            (Chosen::Place(p), Bell::Notices(v)) => state.set_place_notices(p, v),
                            (Chosen::Place(p), Bell::Muted(m)) => state.mute_conversation(p, m),
                            // Only a conversation, a place, offers muting.
                            (Chosen::Group(_), Bell::Muted(_)) => {}
                        }
                    },
                    span { class: "order-tick", {if on { "\u{2713}" } else { "" }} }
                    span { class: "rinch-dropdown-menu__item-label", {name} }
                }
            }
        })
        .collect();
    rsx! {
        DropdownMenu {
            opened_fn: move || open.get(),
            on_close: move || bell.set(None),
            position: "bottom-start",
            width: "220px",
            DropdownMenuTarget {
                button {
                    class: "social-notices",
                    title: "How it tells you of new messages",
                    aria-haspopup: "menu",
                    aria-expanded: {move || if open.get() { "true" } else { "false" }},
                    onclick: move || bell.set((!open.get()).then(|| of.clone())),
                    {format!("\u{1f514} {said} \u{25be}")}
                }
            }
            DropdownMenuDropdown {
                div { class: "order-menu", role: "menu", aria-label: "Notices", {items} }
            }
        }
    }
}

/// A group or place to add: its name, where it is, added on a click.
fn offer_row(
    __scope: &mut RenderScope,
    state: State,
    offer: Shown,
    find: Signal<String>,
) -> NodeHandle {
    let chosen = offer.chosen.clone();
    rsx! {
        div {
            class: "chooser-row splace-offer",
            role: "button",
            onclick: move || {
                state.change_social_edit(|e| match &chosen {
                    Chosen::Group(g) => e.add_group(g.clone()),
                    Chosen::Place(p) => e.add_place(p.clone()),
                });
                find.set(String::new());
            },
            span { class: "name-text",
                span { class: "chooser-faint", {offer.before.clone()} }
                {offer.name.clone()}
            }
            small { class: "chooser-faint", {offer.detail.clone()} }
        }
    }
}

pub const CSS: &str = r#"
.splace { max-width: 100%; min-width: 0; }
.splace-name { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.splace small {
    flex-shrink: 2; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap;
    color: var(--muted); font-size: 11px;
}
.splace .rinch-dropdown-menu, .splace .rinch-dropdown-menu__target { display: flex; flex-shrink: 0; }
.splace .chooser-x { flex-shrink: 0; }
.social-notices {
    padding: 0 2px; border: 0; border-radius: 4px; background: transparent; white-space: nowrap; flex-shrink: 0;
    color: var(--muted); font: inherit; font-size: 11px; cursor: pointer;
}
.social-notices:hover { background: var(--hover); color: var(--ink-2); }
.splace-offer { cursor: pointer; padding-right: 8px; }
.splace-offer small { flex-shrink: 0; font-size: 11.5px; }
.splace-hint { margin: 0; color: var(--muted); font-size: 12.5px; }
"#;

#[cfg(test)]
#[path = "social_panel_places_tests.rs"]
mod tests;
