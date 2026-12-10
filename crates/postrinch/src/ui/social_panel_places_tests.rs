use postrinch_commands::{SocialGroupInfo, SocialPlaceInfo};
use postrinch_store::{
    ContentKind, GroupFound, GroupRef, Notices, PlaceCursors, PlaceKind, PlaceRef, SocialGroup,
    SocialPlace,
};
use serde_json::json;

use super::*;

const ME: &str = "sam@forumall.example";
const RUST: &str = "https://forumall.example/api/groups/rust";

/// A name as the window shows it: isolated for bidirectional text.
fn i(name: &str) -> String {
    format!("\u{2068}{name}\u{2069}")
}

fn group() -> SocialGroupInfo {
    SocialGroupInfo {
        group: SocialGroup {
            account: ME.into(),
            uri: RUST.into(),
            provider: "forumall.example".into(),
            group: json!({ "name": "Rust Audio" }),
            role: Some("member".into()),
            found: GroupFound::Member,
            notices: Some(Notices::MentionsAndReplies),
            asked_page: None,
            unconfirmed: false,
        },
        name: "Rust Audio".into(),
        pending: None,
    }
}

fn channel(name: &str) -> SocialPlaceInfo {
    SocialPlaceInfo {
        place: SocialPlace {
            account: ME.into(),
            id: format!("{RUST}/channels/{name}"),
            kind: PlaceKind::Channel,
            group: Some(RUST.into()),
            followed: true,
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
        may_post: vec![ContentKind::Chat],
        may_reply: Vec::new(),
        may_reply_to: None,
        may_react: true,
        may_moderate: false,
        call_powers: postrinch_commands::CallPowers::default(),
        group_owner: None,
        pending: None,
    }
}

fn conversation() -> SocialPlaceInfo {
    let mut info = channel("Mira");
    info.place.kind = PlaceKind::Conversation;
    info.place.group = None;
    info.place.id = "dm_mira".into();
    info.group_name = None;
    info
}

fn choices() -> Choices {
    Choices {
        groups: vec![group()],
        places: vec![channel("general"), channel("standup"), conversation()],
    }
}

fn group_ref() -> GroupRef {
    GroupRef {
        account: "Sam@ForumAll.example".into(),
        uri: RUST.into(),
    }
}

#[test]
fn chips_name_what_is_known_and_say_where() {
    let general = place_ref(&channel("general"));
    let shown = chips(&[group_ref()], std::slice::from_ref(&general), &choices());
    assert_eq!(shown.len(), 2);
    assert_eq!(shown[0].name, i("Rust Audio"));
    assert_eq!(shown[0].detail, "every channel");
    assert_eq!(
        shown[0].bell,
        Some(Bell::Notices(Some(Notices::MentionsAndReplies)))
    );
    assert_eq!(shown[1].chosen, Chosen::Place(general));
    assert_eq!(shown[1].before, format!("{} \u{203a} ", i("Rust Audio")));
    assert_eq!(shown[1].name, format!("# {}", i("general")));
    assert_eq!(shown[1].detail, "forumall.example");
    assert_eq!(shown[1].bell, Some(Bell::Notices(None)));
}

#[test]
fn a_conversations_chip_offers_to_mute_it() {
    let shown = chips(&[], &[place_ref(&conversation())], &choices());
    assert_eq!(shown[0].bell, Some(Bell::Muted(false)));
    let mut muted = conversation();
    muted.place.muted = true;
    let choices = Choices {
        groups: vec![],
        places: vec![muted.clone()],
    };
    let shown_muted = chips(&[], &[place_ref(&muted)], &choices);
    assert_eq!(shown_muted[0].bell, Some(Bell::Muted(true)));
    assert_eq!(shown[0].before, "");
    assert_eq!(shown[0].name, format!("\u{2709} {}", i("Mira")));
}

#[test]
fn a_place_not_known_yet_shows_by_what_the_view_saved() {
    let unknown = PlaceRef {
        account: "ada@sonic.example".into(),
        id: "https://sonic.example/c/9".into(),
    };
    let shown = chips(&[], std::slice::from_ref(&unknown), &Choices::default());
    assert_eq!(shown[0].name, unknown.id);
    assert_eq!(shown[0].detail, "sonic.example");
    assert_eq!(shown[0].bell, None);
}

#[test]
fn offers_leave_out_what_the_view_has() {
    let general = place_ref(&channel("general"));
    let offered = offers(&[group_ref()], &[general], &choices(), "a");
    let names: Vec<&str> = offered.iter().map(|o| o.name.as_str()).collect();
    assert_eq!(
        names,
        [
            format!("# {}", i("standup")),
            format!("\u{2709} {}", i("Mira"))
        ]
    );
}

#[test]
fn a_groups_offer_says_its_provider() {
    let offered = offers(&[], &[], &choices(), "rust");
    assert_eq!(offered[0].name, i("Rust Audio"));
    assert_eq!(offered[0].detail, "every channel \u{b7} forumall.example");
}

#[test]
fn offers_match_what_is_typed_in_name_group_or_provider() {
    let names = |typed: &str| -> Vec<String> {
        offers(&[], &[], &choices(), typed)
            .into_iter()
            .map(|o| o.name)
            .collect()
    };
    assert_eq!(names("  STAND "), [format!("# {}", i("standup"))]);
    // What is typed is matched as it reads, across the isolates.
    assert_eq!(names("# stand"), [format!("# {}", i("standup"))]);
    assert_eq!(names("audio \u{203a}").len(), 2);
    assert_eq!(names(&i("standup")), [format!("# {}", i("standup"))]);
    assert_eq!(names("rust audio").len(), 3);
    assert_eq!(names("forumall").len(), 4);
    assert!(names("nowhere").is_empty());
    assert!(
        names(" ").is_empty(),
        "nothing is offered until something is typed"
    );
}

/// Ada's account in the same group: its channels are Sam's channels too.
fn with_ada() -> Choices {
    let mut choices = choices();
    let mut general = channel("general");
    general.place.account = "ada@groups.example".into();
    choices.places.push(general);
    choices
}

#[test]
fn the_same_channel_of_two_accounts_says_whose_each_is() {
    let choices = with_ada();
    let offered = offers(&[], &[], &choices, "general");
    let details: Vec<&str> = offered.iter().map(|o| o.detail.as_str()).collect();
    assert_eq!(
        details,
        [
            "forumall.example \u{b7} as @sam@forumall.example",
            "forumall.example \u{b7} as @ada@groups.example",
        ]
    );
    // Typing the account finds its places.
    assert_eq!(offers(&[], &[], &choices, "@ada").len(), 1);
    let ada = place_ref(&choices.places[3]);
    let shown = chips(&[], &[ada], &choices);
    assert_eq!(
        shown[0].detail,
        "forumall.example \u{b7} as @ada@groups.example"
    );
}

#[test]
fn one_account_s_places_say_no_account() {
    let general = place_ref(&channel("general"));
    let shown = chips(&[], &[general], &choices());
    assert!(!shown[0].detail.contains('@'), "{}", shown[0].detail);
}
