//! What All channels says (design/mockups/ofscp-joining.html, "All
//! channels"): every group the person's accounts know, the line under its
//! name, where the account stands in it, and what the filter keeps. Plain
//! functions of what the commands give, so they are tested without a
//! window.

use postrinch_commands::{SocialDirectoryGroup, SocialGroupStanding, SocialPlaceInfo};
use postrinch_model::name_for_window;
use postrinch_store::PlaceRef;

use crate::social_add_flow::shown_actor;
use crate::social_shown::{GroupMark, place_glyph, uri_provider};
use crate::social_ui::place_ref;

/// A group named by the account that knows it and its URI.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct GroupAt {
    pub account: String,
    pub uri: String,
}

impl GroupAt {
    pub fn of(group: &SocialDirectoryGroup) -> Self {
        Self {
            account: group.account.clone(),
            uri: group.uri.clone(),
        }
    }

    /// Whether it is `uri` as `account` (in any spelling) knows it.
    pub fn is(&self, account: &str, uri: &str) -> bool {
        self.uri == uri && self.account.eq_ignore_ascii_case(account)
    }
}

/// What stands at the right of a group's row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stand {
    /// In it: the role, in a pill.
    Role(String),
    /// Kept as in it, but a sync could not confirm it still is: a pill
    /// that says so, in trouble's colours.
    Unconfirmed,
    /// The button that joins a group open to anyone.
    Join,
    /// The button that asks to join one that takes requests.
    Ask,
    /// Nothing to do: said in words.
    Said(&'static str),
}

/// Where the account stands in `group`, as its row shows it. Nothing is
/// offered for a group Postrinch could not read: how it takes members is
/// not known, and neither is whether it is there.
pub fn stand(group: &SocialDirectoryGroup) -> Stand {
    match &group.standing {
        SocialGroupStanding::Member { role, .. } => Stand::Role(role_name(role)),
        SocialGroupStanding::Unconfirmed { .. } => Stand::Unconfirmed,
        SocialGroupStanding::Asked => Stand::Said("Asked \u{b7} waiting for its managers"),
        SocialGroupStanding::Outside { policy } => match policy.as_deref() {
            Some("open") => Stand::Join,
            Some("request") => Stand::Ask,
            Some(_) => Stand::Said("Invite only"),
            None => Stand::Said(""),
        },
    }
}

/// The line under a group's name: its provider, where the account stands
/// or how the group takes members, how many ask to join, and the account
/// when the person has several.
pub fn group_sub(group: &SocialDirectoryGroup, asking: usize, several: bool) -> String {
    let mut parts = vec![uri_provider(&group.uri).unwrap_or_default()];
    match &group.standing {
        SocialGroupStanding::Member { role, .. } => parts.push(you_are(role)),
        SocialGroupStanding::Unconfirmed { .. } => {
            parts.push("can\u{2019}t confirm you\u{2019}re still in it".to_owned());
        }
        SocialGroupStanding::Asked => parts.push("takes requests".to_owned()),
        SocialGroupStanding::Outside { policy } => match policy.as_deref() {
            Some("open") => parts.push("open to anyone".to_owned()),
            Some("request") => parts.push("takes requests".to_owned()),
            Some(_) => parts.push("invite only".to_owned()),
            None => {}
        },
    }
    if asking > 0 {
        parts.push(format!("{asking} asking to join"));
    }
    if several {
        parts.push(shown_actor(&group.account));
    }
    parts.join(" \u{b7} ")
}

/// The group's name, made safe to show; what it is, when Postrinch does not
/// know the name.
pub fn group_name(group: &SocialDirectoryGroup) -> String {
    if group.name == group.uri {
        "A group you follow a channel of".to_owned()
    } else {
        name_for_window(&group.name)
    }
}

/// The group's square.
pub fn group_mark(group: &SocialDirectoryGroup) -> GroupMark {
    GroupMark {
        uri: group.uri.clone(),
        name: group_name(group),
    }
}

/// Whether the account answers the group's join requests. A group's
/// managers may as its moderators do.
pub fn may_answer(group: &SocialDirectoryGroup) -> bool {
    matches!(
        group.standing,
        SocialGroupStanding::Member { manage, moderate, .. } if manage || moderate
    )
}

/// The way out of a group, at the foot of its panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WayOut {
    /// Leave it: its provider is told, and its members see it. Not
    /// Remove beside it, for the next sync would find the person still in
    /// the group and bring it back.
    Leave,
    /// Remove it from the list, telling no one: for a group whose
    /// membership a sync could not confirm, whose provider is not
    /// answering for it, so a leave would fail too.
    Remove,
}

/// How the person gets out of `group`, if they are in it, or are kept as
/// in it. A request to join is not withdrawn here.
pub fn way_out(group: &SocialDirectoryGroup) -> Option<WayOut> {
    match group.standing {
        SocialGroupStanding::Member { .. } => Some(WayOut::Leave),
        SocialGroupStanding::Unconfirmed { .. } => Some(WayOut::Remove),
        SocialGroupStanding::Asked | SocialGroupStanding::Outside { .. } => None,
    }
}

/// Whether the account makes the group's invites.
pub fn may_manage(group: &SocialDirectoryGroup) -> bool {
    matches!(
        group.standing,
        SocialGroupStanding::Member { manage: true, .. }
    )
}

/// The groups the filter keeps: those whose name or provider holds what is
/// typed, with every channel, and those with channels that do, with those
/// channels.
pub fn filtered(groups: &[SocialDirectoryGroup], typed: &str) -> Vec<SocialDirectoryGroup> {
    let typed = typed.trim().to_lowercase();
    if typed.is_empty() {
        return groups.to_vec();
    }
    let holds = |text: &str| text.to_lowercase().contains(&typed);
    groups
        .iter()
        .filter_map(|g| {
            if holds(&group_name(g)) || holds(&uri_provider(&g.uri).unwrap_or_default()) {
                return Some(g.clone());
            }
            let channels: Vec<SocialPlaceInfo> = g
                .channels
                .iter()
                .filter(|c| holds(&c.name))
                .cloned()
                .collect();
            (!channels.is_empty()).then(|| SocialDirectoryGroup {
                channels,
                ..g.clone()
            })
        })
        .collect()
}

/// All channels with one of its channels open: what the header says.
pub fn opened_head(place: &SocialPlaceInfo) -> (String, String) {
    let name = format!("{} {}", place_glyph(place), name_for_window(&place.name));
    let provider = crate::social_shown::place_provider(place);
    let sub = match &place.group_name {
        Some(group) if Some(group) != place.place.group.as_ref() => {
            format!("{} \u{b7} {provider}", name_for_window(group))
        }
        _ => provider,
    };
    (name, sub)
}

/// What was joined, as the banner says it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Landed {
    pub group: GroupAt,
    /// The channel the invite lands in, as a place id.
    pub channel: Option<String>,
}

/// The banner's words, and what it offers to open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Banner {
    /// The group's name, once it was read.
    pub name: Option<String>,
    /// What follows the name.
    pub rest: String,
    /// The channel to open: its place, and its name with its glyph.
    pub open: Option<(PlaceRef, String)>,
}

/// The banner for what was joined, as known now: the group and channel are
/// named once the sync that follows joining has kept them.
pub fn banner(landed: &Landed, groups: &[SocialDirectoryGroup]) -> Banner {
    let group = groups.iter().find(|g| landed.group.is(&g.account, &g.uri));
    let open = landed.channel.as_ref().and_then(|id| {
        let channel = group?.channels.iter().find(|c| c.place.id == *id)?;
        Some((
            place_ref(channel),
            format!(
                "{} {}",
                place_glyph(channel),
                name_for_window(&channel.name)
            ),
        ))
    });
    let landing = open
        .as_ref()
        .map(|(_, name)| format!(", landing in {name}"))
        .unwrap_or_default();
    Banner {
        name: group
            .filter(|g| g.name != g.uri)
            .map(|g| name_for_window(&g.name)),
        rest: format!(
            " on {}{landing}.",
            uri_provider(&landed.group.uri).unwrap_or_default()
        ),
        open,
    }
}

/// A role as a pill names it, made safe to show: `admin` → "Admin".
pub fn role_name(role: &str) -> String {
    let mut chars = role.chars();
    match chars.next() {
        Some(first) => name_for_window(&first.to_uppercase().chain(chars).collect::<String>()),
        None => "Member".to_owned(),
    }
}

/// A member's standing in words: "member", "you are an admin".
fn you_are(role: &str) -> String {
    match role {
        "" | "member" => "member".to_owned(),
        "owner" => "you are the owner".to_owned(),
        role => {
            let vowel = role
                .chars()
                .next()
                .is_some_and(|c| "aeiou".contains(c.to_ascii_lowercase()));
            let role = name_for_window(role);
            format!("you are {} {role}", if vowel { "an" } else { "a" })
        }
    }
}

#[cfg(test)]
#[path = "social_directory_tests.rs"]
mod tests;
