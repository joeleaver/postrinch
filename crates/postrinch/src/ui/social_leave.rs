//! The group panel's way out, after the Leaving Groups mockup
//! (design/mockups/ofscp-leave-group.html): where the person stands, for a
//! group they are in without managing it or one a sync could not confirm,
//! and the foot. Leave group, or Remove from list, sits at its left in the
//! danger colour, as Delete view does, with Done rightmost. Either asks
//! first, at the foot: Cancel, then the confirming button rightmost. While
//! a leave is sent, that button shows it is working and Cancel is Close,
//! for it can't be taken back.

use postrinch_commands::{SocialDirectoryGroup, SocialGroupStanding};
use rinch::prelude::*;

use crate::social_add_flow::shown_actor;
use crate::social_directory::{GroupAt, WayOut, may_answer, role_name, way_out};
use crate::social_leave::{channels_here, question, unconfirmed_about};
use crate::state::State;
use crate::ui::panel;

/// Where the person stands in `group`, for a panel that has nothing else
/// to show: a member's who doesn't answer its requests, or one whose
/// membership can't be confirmed.
pub fn standing_part(
    __scope: &mut RenderScope,
    group: &SocialDirectoryGroup,
) -> Option<NodeHandle> {
    let account = value(__scope, shown_actor(&group.account));
    let channels = value(__scope, channels_here(group));
    let account = panel::field(__scope, "Account", account);
    let channels = panel::field(__scope, "Channels here", channels);
    match &group.standing {
        SocialGroupStanding::Member { role, .. } if !may_answer(group) => {
            let role = value(__scope, role_name(role));
            let role = panel::field(__scope, "Standing", role);
            Some(rsx! {
                div { class: "sinv-part",
                    p { class: "panel-group", "YOU" }
                    {role}
                    {account}
                    {channels}
                }
            })
        }
        SocialGroupStanding::Unconfirmed { .. } => {
            let [why, kept] = unconfirmed_about(group);
            Some(rsx! {
                div { class: "sinv-part",
                    p { class: "panel-group", "WHERE YOU STAND" }
                    p { class: "sleave-about", {why} }
                    p { class: "sleave-about", {kept} }
                    {account}
                    {channels}
                }
            })
        }
        _ => None,
    }
}

fn value(__scope: &mut RenderScope, text: String) -> NodeHandle {
    rsx! { span { class: "sleave-value", {text} } }
}

/// The panel's foot: the way out, if there is one, and Done.
#[component]
pub fn group_foot(state: State, group: SocialDirectoryGroup) -> NodeHandle {
    let ui = state.social.join.invites;
    let leave = state.social.join.leave;
    let at = GroupAt::of(&group);
    let asking = Signal::new(false);
    let watched = at.clone();
    let sending = Memo::new(move || leave.is_sending(&watched));
    let open = Memo::new(move || asking.get() || sending.get());
    let hidden = |shown: bool| if shown { "" } else { "display: none" };
    let way = way_out(&group);
    let link = way.map(|way| {
        let label = match way {
            WayOut::Leave => "Leave group",
            WayOut::Remove => "Remove from list",
        };
        rsx! {
            button { class: "panel-remove", onclick: move || asking.set(true), {label} }
        }
    });
    let ask = way.map(|way| {
        let (bold, rest) = question(&group, way);
        let confirm = match way {
            WayOut::Leave => "Leave",
            WayOut::Remove => "Remove",
        };
        rsx! {
            div {
                class: "panel-foot sleave-asking",
                style: {move || hidden(open.get())},
                p { class: "sleave-say", b { {bold} } {rest} }
                span { class: "spacer" }
                Button {
                    variant: "default",
                    size: "sm",
                    onclick: move || if sending.get() { ui.close() } else { asking.set(false) },
                    {|| if sending.get() { "Close" } else { "Cancel" }}
                }
                Button {
                    variant: "filled",
                    size: "sm",
                    color: "red",
                    loading: {|| sending.get()},
                    onclick: {
                        let at = at.clone();
                        move || {
                            asking.set(false);
                            state.take_group_off(&at, way);
                        }
                    },
                    {confirm}
                }
            }
        }
    });
    rsx! {
        div { style: "display: contents",
            div { class: "panel-foot", style: {move || hidden(!open.get())},
                {link}
                span { class: "spacer" }
                Button { variant: "filled", size: "sm", onclick: move || ui.close(), "Done" }
            }
            {ask}
        }
    }
}

pub const CSS: &str = r#"
.sleave-asking { flex-wrap: wrap; align-items: flex-start; }
.sleave-say { flex: 1 1 100%; margin: 0 0 4px; color: var(--ink-2); font-size: 13px; line-height: 1.5; overflow-wrap: anywhere; }
.sleave-say b { color: var(--ink); }
.sleave-about { margin: 0; color: var(--ink-2); font-size: 13px; line-height: 1.5; }
.sleave-value { min-width: 0; font-size: 13px; color: var(--ink); overflow-wrap: anywhere; }
"#;

#[cfg(test)]
#[path = "social_leave_tests.rs"]
mod tests;
