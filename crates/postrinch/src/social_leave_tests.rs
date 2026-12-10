use postrinch_commands::{SocialGroupStanding, SocialPlaceInfo};
use postrinch_store::{PlaceCursors, PlaceKind, SocialPlace};
use serde_json::json;

use super::*;
use crate::social_directory::Landed;

const ME: &str = "joe@forumall.example";
const SPEC: &str = "https://ofscp.example/api/groups/spec";
const SYNTH: &str = "https://sonic.example/api/groups/synth";

/// A name as the window shows it: isolated for bidirectional text.
fn i(name: &str) -> String {
    format!("\u{2068}{name}\u{2069}")
}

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
        group_name: None,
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
        group: None,
        channels: vec![channel(uri, "drafts"), channel(uri, "interop")],
    }
}

fn member() -> SocialGroupStanding {
    SocialGroupStanding::Member {
        role: "member".into(),
        manage: false,
        moderate: false,
    }
}

fn unsure() -> SocialGroupStanding {
    SocialGroupStanding::Unconfirmed {
        role: "member".into(),
    }
}

#[test]
fn leaving_asks_saying_who_is_told_and_what_goes() {
    let (bold, rest) = question(&group(SPEC, "OFSCP spec", member()), WayOut::Leave);
    assert_eq!(bold, format!("Leave {}?", i("OFSCP spec")));
    assert_eq!(
        rest,
        " This is sent to ofscp.example as you, and the group\u{2019}s members will see that \
         you left. Its 2 channels go from your list, here and on your other devices. To come \
         back, you join again."
    );
    let mut one = group(SPEC, "OFSCP spec", member());
    one.channels.truncate(1);
    assert!(
        question(&one, WayOut::Leave)
            .1
            .contains(" Its channel goes from")
    );
}

/// Channels the person follows stay, as home's follows bring them back:
/// the question says so, and counts only what goes.
#[test]
fn followed_channels_are_said_to_stay() {
    let mut spec = group(SPEC, "OFSCP spec", member());
    spec.channels[0].place.followed = true;
    let rest = question(&spec, WayOut::Leave).1;
    assert!(rest.contains(" One of its channels goes from"), "{rest}");
    assert!(
        rest.contains(" The channel you follow stays until you unfollow it."),
        "{rest}"
    );
    let mut synth = group(SYNTH, "Synth Makers", unsure());
    synth.channels[0].place.followed = true;
    let rest = question(&synth, WayOut::Remove).1;
    assert!(
        rest.contains(" It goes from this computer, with one of its channels and its messages,"),
        "{rest}"
    );
    for c in &mut synth.channels {
        c.place.followed = true;
    }
    let rest = question(&synth, WayOut::Remove).1;
    assert!(
        rest.contains(" It goes from this computer and from your list on"),
        "{rest}"
    );
    assert!(
        rest.contains(" The 2 channels you follow stay until you unfollow them."),
        "{rest}"
    );
}

#[test]
fn removing_asks_saying_that_no_one_is_told() {
    let (bold, rest) = question(&group(SYNTH, "Synth Makers", unsure()), WayOut::Remove);
    assert_eq!(
        bold,
        format!("Remove {} from your list?", i("Synth Makers"))
    );
    assert_eq!(
        rest,
        " No one is told, and if you are still in it, you stay in. It goes from this \
         computer, with its channels and their messages, and from your list on \
         forumall.example, so your other devices stop listing it too. To see it again, you \
         join again."
    );
}

#[test]
fn an_unconfirmed_group_says_why_and_what_stays() {
    let [why, kept] = unconfirmed_about(&group(SYNTH, "Synth Makers", unsure()));
    assert!(
        why.starts_with("sonic.example won\u{2019}t let Postrinch read this group"),
        "{why}"
    );
    assert_eq!(
        kept,
        "Its 2 channels and their messages stay here until you remove it."
    );
    assert_eq!(
        channels_here(&group(SYNTH, "Synth Makers", unsure())),
        format!("# {}, # {}", i("drafts"), i("interop"))
    );
    let mut none = group(SYNTH, "Synth Makers", unsure());
    none.channels.clear();
    assert_eq!(channels_here(&none), "None");
}

#[test]
fn the_owner_is_refused_in_a_sentence_of_its_own() {
    let refused = SocialError::OwnerCannotLeave {
        group: SPEC.into(),
        provider: "forumall.example".into(),
        detail: Some("the owner must transfer ownership before leaving".into()),
    };
    let (panel, title) = refusal(&refused, "Rust Audio", WayOut::Leave);
    assert_eq!(
        panel,
        "You own Rust Audio, so forumall.example won\u{2019}t let you leave yet: \u{201c}the \
         owner must transfer ownership before leaving\u{201d}."
    );
    assert_eq!(
        title,
        "Couldn\u{2019}t leave Rust Audio: forumall.example won\u{2019}t let its owner leave, \
         \u{201c}the owner must transfer ownership before leaving\u{201d}."
    );
    assert!(!panel.contains("meanwhile"));
}

#[test]
fn any_other_refusal_says_what_was_not_done() {
    let (panel, title) = refusal(&SocialError::InviteUsedUp, "Synth Makers", WayOut::Remove);
    assert_eq!(panel, trouble(&SocialError::InviteUsedUp));
    assert_eq!(
        title,
        format!("Couldn\u{2019}t remove Synth Makers. {panel}")
    );
    assert_eq!(
        farewell(WayOut::Leave, "OFSCP spec"),
        "You left OFSCP spec."
    );
    assert_eq!(
        farewell(WayOut::Remove, "Synth Makers"),
        "Synth Makers is gone from your list. No one was told."
    );
}

fn at(uri: &str) -> GroupAt {
    GroupAt {
        account: ME.into(),
        uri: uri.into(),
    }
}

/// The window with both groups listed, and `uri`'s panel open.
fn state(uri: &str) -> State {
    let state = State::with(crate::appearance::Settings::default());
    state.watch_gone();
    state.social.join.groups.set(Some(vec![
        group(SPEC, "OFSCP spec", member()),
        group(SYNTH, "Synth Makers", unsure()),
    ]));
    state.toggle_group_panel(&at(uri));
    state
}

fn told(state: State) -> Option<String> {
    state.error.shown().map(|notice| notice.text)
}

/// A leave of `uri` under way, as the panel's `turn`th opening asked it.
fn sending(state: State, uri: &str) -> (u64, Attempt) {
    let ui = state.social.join;
    ui.leave.sending.update(|s| {
        s.insert(at(uri));
    });
    ui.invites.busy.set(true);
    let attempt = state.error.start(action(WayOut::Leave), object(&at(uri)));
    (ui.invites.turn(), attempt)
}

#[test]
fn leaving_while_sync_is_off_says_so_in_the_panel() {
    let state = state(SPEC);
    state.take_group_off(&at(SPEC), WayOut::Leave);
    let ui = state.social.join;
    assert_eq!(ui.invites.trouble.get().as_deref(), Some(OFF));
    assert!(!ui.invites.busy.get());
    assert!(!ui.leave.is_sending(&at(SPEC)));
    assert_eq!(told(state), None, "said in the panel");
}

#[test]
fn a_group_left_closes_its_panel_and_the_banner_says_so_once() {
    let state = state(SPEC);
    let ui = state.social.join;
    ui.landed.set(Some(Landed {
        group: at(SYNTH),
        channel: None,
    }));
    let (turn, attempt) = sending(state, SPEC);
    state.taken_off(
        &at(SPEC),
        WayOut::Leave,
        "OFSCP spec",
        turn,
        attempt,
        Ok(Ok(())),
    );
    assert_eq!(ui.invites.open.get(), None);
    assert!(!ui.leave.is_sending(&at(SPEC)));
    assert_eq!(
        ui.leave.farewell.get().as_deref(),
        Some("You left OFSCP spec.")
    );
    assert_eq!(ui.landed.get(), None, "one banner at a time");
    // Another view opened: it has said what it had to.
    state.leave_joining();
    assert_eq!(ui.leave.farewell.get(), None);
}

#[test]
fn a_refusal_is_said_in_its_panel_while_that_is_shown() {
    let state = state(SPEC);
    let ui = state.social.join;
    let (turn, attempt) = sending(state, SPEC);
    let refused = SocialError::OwnerCannotLeave {
        group: SPEC.into(),
        provider: "ofscp.example".into(),
        detail: None,
    };
    state.taken_off(
        &at(SPEC),
        WayOut::Leave,
        "OFSCP spec",
        turn,
        attempt,
        Ok(Err(refused)),
    );
    assert_eq!(
        ui.invites.trouble.get().as_deref(),
        Some("You own OFSCP spec, so ofscp.example won\u{2019}t let you leave yet.")
    );
    assert!(!ui.invites.busy.get());
    assert!(ui.invites.is_of(&at(SPEC)), "the group stays as it was");
    assert_eq!(told(state), None);
}

#[test]
fn a_refusal_after_the_panel_closed_is_said_in_the_title_bar_until_a_leave_works() {
    let state = state(SPEC);
    let ui = state.social.join;
    let (turn, attempt) = sending(state, SPEC);
    // Close: it goes on.
    ui.invites.close();
    assert!(ui.leave.is_sending(&at(SPEC)));
    let refused = SocialError::OwnerCannotLeave {
        group: SPEC.into(),
        provider: "ofscp.example".into(),
        detail: None,
    };
    state.taken_off(
        &at(SPEC),
        WayOut::Leave,
        "OFSCP spec",
        turn,
        attempt,
        Ok(Err(refused)),
    );
    assert_eq!(
        told(state).as_deref(),
        Some("Couldn\u{2019}t leave OFSCP spec: ofscp.example won\u{2019}t let its owner leave.")
    );
    assert_eq!(ui.invites.trouble.get(), None);
    let (turn, attempt) = sending(state, SPEC);
    state.taken_off(
        &at(SPEC),
        WayOut::Leave,
        "OFSCP spec",
        turn,
        attempt,
        Ok(Ok(())),
    );
    assert_eq!(told(state), None);
}
