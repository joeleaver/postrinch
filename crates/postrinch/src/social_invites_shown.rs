//! What the group panel says (design/mockups/ofscp-joining.html, "Group
//! panel"): its requests and invites, and the choices its form offers.
//! Plain functions, so they are tested without a window.

use jiff::Zoned;
use jiff::tz::TimeZone;
use postrinch_commands::{SocialDirectoryGroup, SocialPlaceInfo};
use postrinch_model::name_for_window;
use postrinch_social::GroupInvite;
use postrinch_store::social_account_key;
use serde_json::Value;

use crate::social_directory::role_name;
use crate::social_invites::PLAIN;
use crate::social_shown::place_glyph;

/// The role a member has when an invite names none (§5.6).
const MEMBER: &str = "member";
/// Roles an invite does not give: the owner is who made the group, and a
/// guest is no member (§5.6 `grantsGuest`).
const NOT_GIVEN: [&str; 2] = ["owner", "guest"];

/// What the group panel is built from, as its key: what it shows, the
/// choices its form offers, and which channels are followed, as its way
/// out counts those that stay (`social_leave::question`). A reload that
/// changes none of these keeps the panel, and a form being filled in it.
pub fn panel_key(group: &SocialDirectoryGroup) -> String {
    let followed: Vec<&str> = group
        .channels
        .iter()
        .filter(|c| c.place.followed)
        .map(|c| c.place.id.as_str())
        .collect();
    format!(
        "{}|{}|{}|{:?}|{:?}|{:?}|{followed:?}",
        group.account,
        group.uri,
        group.name,
        group.standing,
        channel_choices(group),
        role_choices(group)
    )
}

/// The channels an invite may land in, as the form offers them: what it
/// keeps (the place id), and what it says.
pub fn channel_choices(group: &SocialDirectoryGroup) -> Vec<(String, String)> {
    let none = (PLAIN.to_owned(), "No channel".to_owned());
    std::iter::once(none)
        .chain(
            group
                .channels
                .iter()
                .map(|c| (c.place.id.clone(), channel_name(c))),
        )
        .collect()
}

/// The roles an invite may give, as the form offers them: what it keeps
/// ([`PLAIN`] for a member), and what it says: those every group has and the
/// group's own, its `roles` (§5.2). An invite giving any other is refused
/// (§5.6), even one the group's permissions name.
pub fn role_choices(group: &SocialDirectoryGroup) -> Vec<(String, String)> {
    let object = group.group.as_ref().map(|g| &g.group.group);
    let mut out = vec![(PLAIN.to_owned(), "Member".to_owned())];
    let mut add = |name: &str, label: String| {
        let given = name != MEMBER && !NOT_GIVEN.contains(&name) && !name.is_empty();
        if given && !out.iter().any(|(n, _)| n == name) {
            out.push((name.to_owned(), label));
        }
    };
    let defined = object
        .and_then(|o| o.get("roles"))
        .and_then(Value::as_array);
    for role in defined.into_iter().flatten() {
        if let Some(name) = role.get("name").and_then(Value::as_str) {
            let label = role.get("label").and_then(Value::as_str);
            add(name, label.map_or_else(|| role_name(name), name_for_window));
        }
    }
    // The one role every group has beside a member's (§5.2).
    add("admin", role_name("admin"));
    out
}

/// An invite's first line: where it lands and the role it gives.
pub fn invite_title(invite: &GroupInvite, group: Option<&SocialDirectoryGroup>) -> String {
    let role = name_for_window(invite.role.as_deref().unwrap_or(MEMBER));
    let Some(channel) = &invite.channel else {
        return role;
    };
    let known = group
        .into_iter()
        .flat_map(|g| &g.channels)
        .find(|c| c.place.id == *channel);
    match known {
        Some(channel) => format!("{} \u{b7} {role}", channel_name(channel)),
        None => format!("a channel \u{b7} {role}"),
    }
}

/// An invite's second line: its uses, when it stops working, who made it
/// and when. `me` is the account the panel acts as.
pub fn invite_about(invite: &GroupInvite, me: &str, now: &Zoned) -> String {
    let uses = match invite.max_uses {
        Some(max) => format!("{} of {max} used", invite.uses),
        None => format!("{} used", invite.uses),
    };
    let by = if social_account_key(&invite.created_by) == social_account_key(me) {
        "you".to_owned()
    } else {
        name_for_window(&invite.created_by)
    };
    format!(
        "{uses} \u{b7} {} \u{b7} by {by}, {}",
        expires(invite.expires_at, now),
        ago(invite.created_at, now)
    )
}

/// When something happened: "just now", "5 min ago", "2 h ago" today,
/// "yesterday", then the date.
pub fn ago(at_ms: i64, now: &Zoned) -> String {
    let Some(at) = zoned(at_ms, now.time_zone()) else {
        return String::new();
    };
    let minutes = (now.timestamp().as_millisecond() - at_ms) / 60_000;
    if minutes < 1 {
        "just now".to_owned()
    } else if minutes < 60 {
        format!("{minutes} min ago")
    } else if at.date() == now.date() {
        format!("{} h ago", minutes / 60)
    } else if now.date().yesterday().is_ok_and(|y| y == at.date()) {
        "yesterday".to_owned()
    } else if at.year() == now.year() {
        at.strftime("%-d %b").to_string()
    } else {
        at.strftime("%-d %b %Y").to_string()
    }
}

/// When an invite stops working.
fn expires(at_ms: Option<i64>, now: &Zoned) -> String {
    let Some(at) = at_ms else {
        return "never expires".to_owned();
    };
    let minutes = (at - now.timestamp().as_millisecond()) / 60_000;
    if minutes < 0 {
        return "expired".to_owned();
    }
    let hours = (minutes + 30) / 60;
    let days = (hours + 12) / 24;
    match (days, hours, minutes) {
        (2.., _, _) => format!("expires in {days} days"),
        (1, 24.., _) => "expires in a day".to_owned(),
        (_, 1.., _) => format!("expires in {hours} h"),
        _ => format!("expires in {} min", minutes.max(1)),
    }
}

fn channel_name(channel: &SocialPlaceInfo) -> String {
    format!(
        "{} {}",
        place_glyph(channel),
        name_for_window(&channel.name)
    )
}

fn zoned(at_ms: i64, tz: &TimeZone) -> Option<Zoned> {
    jiff::Timestamp::from_millisecond(at_ms)
        .ok()
        .map(|t| t.to_zoned(tz.clone()))
}

#[cfg(test)]
#[path = "social_invites_shown_tests.rs"]
mod tests;
