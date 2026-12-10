use postrinch_commands::SocialGroupInfo;
use postrinch_store::{GroupFound, PlaceCursors, PlaceKind, SocialGroup, SocialPlace};
use serde_json::json;

use super::*;

/// A name as the window shows it: isolated for bidirectional text.
fn i(name: &str) -> String {
    format!("\u{2068}{name}\u{2069}")
}

const ME: &str = "sam@forumall.example";
const RUST: &str = "https://forumall.example/api/groups/rust";
const SYNTH: &str = "https://sonic.example/api/groups/synth";

fn channel(group: &str, name: &str) -> SocialPlaceInfo {
    SocialPlaceInfo {
        place: SocialPlace {
            account: ME.into(),
            id: format!("{group}/channels/{name}"),
            kind: PlaceKind::Channel,
            group: Some(group.into()),
            followed: false,
            last_activity: None,
            object: json!({ "name": name }),
            cursors: PlaceCursors::default(),
            read_marker: None,
            notices: None,
            muted: false,
        },
        name: name.into(),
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
    }
}

fn group(uri: &str, name: &str, standing: SocialGroupStanding) -> SocialDirectoryGroup {
    SocialDirectoryGroup {
        account: ME.into(),
        uri: uri.into(),
        name: name.into(),
        standing,
        group: Some(SocialGroupInfo {
            group: SocialGroup {
                account: ME.into(),
                uri: uri.into(),
                provider: "forumall.example".into(),
                group: json!({ "name": name }),
                role: None,
                found: GroupFound::Member,
                notices: None,
                asked_page: None,
                unconfirmed: false,
            },
            name: name.into(),
            pending: None,
        }),
        channels: vec![channel(uri, "general"), channel(uri, "standup")],
    }
}

fn member(role: &str) -> SocialGroupStanding {
    SocialGroupStanding::Member {
        role: role.into(),
        manage: role == "admin",
        moderate: role != "member",
    }
}

fn outside(policy: Option<&str>) -> SocialGroupStanding {
    SocialGroupStanding::Outside {
        policy: policy.map(str::to_owned),
    }
}

#[test]
fn each_standing_offers_its_one_thing() {
    let stand_of = |s| stand(&group(RUST, "Rust Audio", s));
    assert_eq!(stand_of(member("admin")), Stand::Role(i("Admin")));
    assert_eq!(
        stand_of(member("\u{202e}admin")),
        Stand::Role(i("\u{202e}admin"))
    );
    assert_eq!(stand_of(member("")), Stand::Role("Member".into()));
    assert_eq!(stand_of(outside(Some("open"))), Stand::Join);
    assert_eq!(stand_of(outside(Some("request"))), Stand::Ask);
    assert_eq!(
        stand_of(outside(Some("invite"))),
        Stand::Said("Invite only")
    );
    assert_eq!(stand_of(outside(None)), Stand::Said(""));
    assert_eq!(
        stand_of(SocialGroupStanding::Asked),
        Stand::Said("Asked \u{b7} waiting for its managers")
    );
}

#[test]
fn the_line_under_a_group_says_its_provider_and_standing() {
    let sub = |s, asking, several| group_sub(&group(RUST, "Rust Audio", s), asking, several);
    assert_eq!(
        sub(member("admin"), 2, false),
        format!(
            "forumall.example \u{b7} you are an {} \u{b7} 2 asking to join",
            i("admin")
        )
    );
    assert_eq!(
        sub(member("member"), 0, false),
        "forumall.example \u{b7} member"
    );
    assert_eq!(
        sub(member("moderator"), 0, false),
        format!("forumall.example \u{b7} you are a {}", i("moderator"))
    );
    assert_eq!(
        sub(member("owner"), 0, false),
        "forumall.example \u{b7} you are the owner"
    );
    assert_eq!(
        sub(outside(Some("open")), 0, true),
        "forumall.example \u{b7} open to anyone \u{b7} @sam@forumall.example"
    );
    assert_eq!(sub(outside(None), 0, false), "forumall.example");
}

#[test]
fn only_those_who_may_get_the_panel() {
    let admin = group(RUST, "Rust Audio", member("admin"));
    assert!(may_manage(&admin) && may_answer(&admin));
    let moderator = group(RUST, "Rust Audio", member("moderator"));
    assert!(!may_manage(&moderator) && may_answer(&moderator));
    let manager = group(
        RUST,
        "Rust Audio",
        SocialGroupStanding::Member {
            role: "host".into(),
            manage: true,
            moderate: false,
        },
    );
    assert!(may_manage(&manager) && may_answer(&manager));
    let asked = group(RUST, "Rust Audio", SocialGroupStanding::Asked);
    assert!(!may_manage(&asked) && !may_answer(&asked));
}

#[test]
fn the_filter_keeps_groups_and_channels_that_match() {
    let groups = [
        group(RUST, "Rust Audio", member("member")),
        group(SYNTH, "Synth Makers", outside(Some("open"))),
    ];
    assert_eq!(filtered(&groups, "  ").len(), 2);
    let by_name = filtered(&groups, "synth");
    assert_eq!(by_name.len(), 1);
    assert_eq!(by_name[0].channels.len(), 2, "all of a group that matches");
    assert_eq!(filtered(&groups, "SONIC.example").len(), 1);
    let by_channel = filtered(&groups, "standup");
    assert_eq!(by_channel.len(), 2);
    assert!(by_channel.iter().all(|g| g.channels.len() == 1));
    assert!(filtered(&groups, "nothing like it").is_empty());
}

#[test]
fn a_group_not_read_is_not_shown_by_its_uri() {
    let unread = group(SYNTH, SYNTH, outside(None));
    assert_eq!(group_name(&unread), "A group you follow a channel of");
    assert_eq!(group_mark(&unread).initial(), "A");
}

#[test]
fn the_banner_names_what_was_joined_once_it_is_kept() {
    let landed = Landed {
        group: GroupAt {
            account: "Sam@forumall.example".into(),
            uri: SYNTH.into(),
        },
        channel: Some(format!("{SYNTH}/channels/general")),
    };
    let before = banner(&landed, &[]);
    assert_eq!(before.name, None);
    assert_eq!(before.rest, " on sonic.example.");
    assert_eq!(before.open, None);
    let groups = [group(SYNTH, "Synth Makers", member("member"))];
    let kept = banner(&landed, &groups);
    assert_eq!(kept.name, Some(i("Synth Makers")));
    assert_eq!(
        kept.rest,
        format!(" on sonic.example, landing in # {}.", i("general"))
    );
    let (place, name) = kept.open.unwrap();
    assert_eq!(place.id, format!("{SYNTH}/channels/general"));
    assert_eq!(name, format!("# {}", i("general")));
    let nowhere = Landed {
        channel: None,
        ..landed
    };
    assert_eq!(banner(&nowhere, &groups).open, None);
}

#[test]
fn an_open_channels_header_says_where_it_is() {
    assert_eq!(
        opened_head(&channel(RUST, "general")),
        (
            format!("# {}", i("general")),
            format!("{} \u{b7} forumall.example", i("Rust Audio"))
        )
    );
    let mut unnamed = channel(RUST, "general");
    unnamed.group_name = None;
    assert_eq!(opened_head(&unnamed).1, "forumall.example");
}

fn unconfirmed() -> SocialGroupStanding {
    SocialGroupStanding::Unconfirmed {
        role: "admin".into(),
    }
}

#[test]
fn a_group_a_sync_could_not_confirm_says_so_and_offers_nothing_to_manage() {
    let unsure = group(SYNTH, "Synth Makers", unconfirmed());
    assert_eq!(stand(&unsure), Stand::Unconfirmed);
    assert_eq!(
        group_sub(&unsure, 0, false),
        "sonic.example \u{b7} can\u{2019}t confirm you\u{2019}re still in it"
    );
    assert!(!may_answer(&unsure) && !may_manage(&unsure));
}

#[test]
fn a_member_may_leave_an_unconfirmed_group_only_be_removed() {
    let way = |s| way_out(&group(RUST, "Rust Audio", s));
    for role in ["owner", "admin", "moderator", "member"] {
        assert_eq!(way(member(role)), Some(WayOut::Leave), "{role}");
    }
    assert_eq!(way(unconfirmed()), Some(WayOut::Remove));
    // Withdrawing a request, or leaving what one is not in, is not here.
    assert_eq!(way(SocialGroupStanding::Asked), None);
    assert_eq!(way(outside(Some("open"))), None);
    assert_eq!(way(outside(None)), None);
}
