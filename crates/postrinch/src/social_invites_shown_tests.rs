use postrinch_commands::{SocialGroupInfo, SocialGroupStanding};
use postrinch_store::{GroupFound, PlaceCursors, PlaceKind, SocialGroup, SocialPlace};
use serde_json::json;

use super::*;

/// A name as the window shows it: isolated for bidirectional text.
fn i(name: &str) -> String {
    format!("\u{2068}{name}\u{2069}")
}

const ME: &str = "sam@forumall.example";
const RUST: &str = "https://forumall.example/api/groups/rust";
const MIN: i64 = 60_000;
const HOUR: i64 = 60 * MIN;
const DAY: i64 = 24 * HOUR;

fn now() -> Zoned {
    "2026-11-30T15:00:00[UTC]".parse().unwrap()
}

fn now_ms() -> i64 {
    now().timestamp().as_millisecond()
}

fn group(object: Value) -> SocialDirectoryGroup {
    let general = SocialPlaceInfo {
        place: SocialPlace {
            account: ME.into(),
            id: format!("{RUST}/channels/general"),
            kind: PlaceKind::Channel,
            group: Some(RUST.into()),
            followed: true,
            last_activity: None,
            object: json!({ "name": "general" }),
            cursors: PlaceCursors::default(),
            read_marker: None,
            notices: None,
            muted: false,
        },
        name: "general".into(),
        group_name: Some("Rust Audio".into()),
        unread: 0,
        mentions: 0,
        may_post: Vec::new(),
        may_reply: Vec::new(),
        may_reply_to: None,
        may_react: true,
        may_moderate: false,
        call_powers: postrinch_commands::CallPowers::default(),
        group_owner: None,
        pending: None,
    };
    SocialDirectoryGroup {
        account: ME.into(),
        uri: RUST.into(),
        name: "Rust Audio".into(),
        standing: SocialGroupStanding::Member {
            role: "admin".into(),
            manage: true,
            moderate: true,
        },
        group: Some(SocialGroupInfo {
            group: SocialGroup {
                account: ME.into(),
                uri: RUST.into(),
                provider: "forumall.example".into(),
                group: object,
                role: Some("admin".into()),
                found: GroupFound::Member,
                notices: None,
                asked_page: None,
                unconfirmed: false,
            },
            name: "Rust Audio".into(),
            pending: None,
        }),
        channels: vec![general],
    }
}

fn invite() -> GroupInvite {
    GroupInvite {
        id: "inv_1".into(),
        channel: Some(format!("{RUST}/channels/general")),
        role: None,
        uses: 0,
        max_uses: Some(10),
        expires_at: Some(now_ms() + 7 * DAY - 5_000),
        created_by: "Sam@forumall.example".into(),
        created_at: now_ms() - 5_000,
    }
}

#[test]
fn the_roles_offered_are_the_groups_own() {
    let names = |g| -> Vec<String> { role_choices(&g).into_iter().map(|(_, l)| l).collect() };
    assert_eq!(names(group(json!({}))), ["Member".to_owned(), i("Admin")]);
    let object = json!({
        "roles": [{ "name": "mod", "label": "Mod\u{202e}erator" }, { "name": "member" }],
        "permissions": { "moderate": ["admin", "mod", "elder"] },
    });
    assert_eq!(
        names(group(object.clone())),
        ["Member".to_owned(), i("Mod\u{202e}erator"), i("Admin")]
    );
    let values: Vec<String> = role_choices(&group(object))
        .into_iter()
        .map(|(v, _)| v)
        .collect();
    assert_eq!(values, [PLAIN, "mod", "admin"]);
}

#[test]
fn the_channels_offered_are_the_groups_after_none() {
    assert_eq!(
        channel_choices(&group(json!({}))),
        [
            (PLAIN.to_owned(), "No channel".to_owned()),
            (
                format!("{RUST}/channels/general"),
                format!("# {}", i("general"))
            ),
        ]
    );
}

#[test]
fn an_invite_says_where_it_lands_and_what_is_left_of_it() {
    let g = group(json!({}));
    assert_eq!(
        invite_title(&invite(), Some(&g)),
        format!("# {} \u{b7} {}", i("general"), i("member"))
    );
    assert_eq!(
        invite_about(&invite(), ME, &now()),
        "0 of 10 used \u{b7} expires in 7 days \u{b7} by you, just now"
    );
    let old = GroupInvite {
        channel: None,
        role: Some("admin".into()),
        uses: 14,
        max_uses: None,
        expires_at: None,
        created_by: "mira@forumall.example".into(),
        created_at: now_ms() - 27 * DAY,
        ..invite()
    };
    assert_eq!(invite_title(&old, Some(&g)), i("admin"));
    assert_eq!(
        invite_about(&old, ME, &now()),
        format!(
            "14 used \u{b7} never expires \u{b7} by {}, 3 Nov",
            i("mira@forumall.example")
        )
    );
    let gone = GroupInvite {
        channel: Some("https://forumall.example/api/groups/rust/channels/x".into()),
        ..invite()
    };
    assert_eq!(
        invite_title(&gone, Some(&g)),
        format!("a channel \u{b7} {}", i("member"))
    );
}

#[test]
fn times_past_read_as_people_say_them() {
    let said = |before| ago(now_ms() - before, &now());
    assert_eq!(said(0), "just now");
    assert_eq!(said(-MIN), "just now", "a provider's clock a little ahead");
    assert_eq!(said(5 * MIN), "5 min ago");
    assert_eq!(said(2 * HOUR), "2 h ago");
    assert_eq!(said(20 * HOUR), "yesterday");
    assert_eq!(said(27 * DAY), "3 Nov");
    assert_eq!(said(365 * DAY), "30 Nov 2025");
}

#[test]
fn an_invites_end_is_rounded_to_what_it_was_made_for() {
    let left = |ms: i64| expires(Some(now_ms() + ms), &now());
    assert_eq!(expires(None, &now()), "never expires");
    assert_eq!(left(30 * DAY - MIN), "expires in 30 days");
    assert_eq!(left(DAY - MIN), "expires in a day");
    assert_eq!(left(14 * HOUR), "expires in 14 h");
    assert_eq!(left(10 * MIN), "expires in 10 min");
    assert_eq!(left(-HOUR), "expired");
}

/// Following or unfollowing a channel changes what the way out says goes,
/// so the panel is built again; nothing else that changes nothing shown
/// does.
#[test]
fn the_panel_key_follows_which_channels_are_followed() {
    let shown = group(json!({}));
    assert_eq!(panel_key(&shown), panel_key(&shown.clone()));
    let mut unfollowed = shown.clone();
    unfollowed.channels[0].place.followed = false;
    assert_ne!(panel_key(&shown), panel_key(&unfollowed));
}
