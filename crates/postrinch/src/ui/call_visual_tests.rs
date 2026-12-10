//! The call screen and the way into it, in the calls mockup's states
//! (`design/mockups/ofscp-calls.html`): a quiet call channel and Start a
//! call (02-quiet), a call on and Join (01-live), the voice call (06),
//! its device menu (07), a moderator's menu on a tile (08), Leave or End
//! for everyone (09), the video grid (10), the speaker past six (11), the
//! notices over the stage, and the line after a call ends (21). Laid out
//! in the window's fonts, theme and sheets over the demo store, and
//! looked at as a person sees it (`social_visual_checks.rs`).

use postrinch_calls::{Device, DeviceLists, Notice};
use postrinch_commands::CallPowers;
use postrinch_social::Moderation;

use super::call_visual_window::OnStandup;
use super::social_visual_checks::*;
use crate::call_act::Act;
use crate::call_stage::Layout;
use crate::call_test_views::{Person, crowd, standup};
use crate::social_ui::place_ref;

fn everything() -> CallPowers {
    CallPowers {
        mute: true,
        deafen: true,
        remove: true,
        move_out: true,
        end: true,
    }
}

fn shown(on: &OnStandup, selector: &str) -> bool {
    on.w.app.query(selector).is_some() && on.w.app.bounds(selector).width > 0.0
}

/// Quiet: nobody in a call, Start a call under the line; it opens getting
/// ready to start one there.
#[test]
fn a_quiet_call_channel_starts_a_call_through_getting_ready() {
    let mut on = OnStandup::open(CallPowers::default());
    let app = &on.w.app;
    let line = reads_at(
        app,
        ".scall b",
        "No call in \u{2068}standup\u{2069} right now",
    );
    let start = reads_at(app, ".scall-go", "Start a call");
    assert!(start.y > line.y + line.height, "under the line");
    assert!(
        !app.text(".scall").contains("can't"),
        "nothing says calls can't be joined"
    );
    on.w.app.click_on(".scall-go");
    on.w.app.settle();
    reads_at(
        &on.w.app,
        ".cready-start",
        "Start a call in \u{2068}standup\u{2069}",
    );
    reads_at(&on.w.app, ".cready-foot button", "Start call");
    on.w.app.click_on(".cready-foot button:first-child");
    on.w.app.settle();
    assert!(shown(&on, ".scall-go"), "Cancel goes back to the channel");
}

/// A call on: who is in it, and Join, which opens getting ready naming
/// them.
#[test]
fn a_call_on_offers_join() {
    let mut on = OnStandup::open(CallPowers::default());
    on.w.state.social.places.update(|(_, places)| {
        for p in places.iter_mut().filter(|p| p.name.ends_with("standup")) {
            p.place.object["call"] = serde_json::json!({
                "state": "active",
                "participants": [{"user": "mira@forumall.example"}, {"user": "tomas@sonic.example"}],
            });
        }
    });
    on.w.app.settle();
    let app = &on.w.app;
    reads_at(app, ".scall-live", "In a call");
    assert_eq!(app.query_all(".scall-person").len(), 2);
    let join = reads_at(app, ".scall-go", "Join");
    let who = seen_at(app, ".scall-who");
    assert!(join.y > who.y + who.height, "under who is in it");
    on.w.app.click_on(".scall-go");
    on.w.app.settle();
    let heading = on.w.app.text(".cready-live");
    assert!(heading.contains("in the call"), "{heading}");
    reads_at(&on.w.app, ".cready-foot button", "Join");
}

/// A voice call: everyone's face on the dark stage, oneself last, the one
/// speaking ringed, the muted and the deafened marked; the clock, the
/// controls and Leave under it.
#[test]
fn a_voice_call_shows_faces_and_the_controls() {
    let mut on = OnStandup::open(CallPowers::default());
    on.in_call(&standup(), 245);
    let app = &on.w.app;
    let stage = seen_at(app, ".cstage");
    let tiles = app.query_all(".ctile.voice");
    assert_eq!(tiles.len(), 4, "three and oneself");
    let boxes: Vec<_> = tiles.iter().map(|t| within_seen(app, t, stage)).collect();
    apart(&boxes, "the tiles");
    assert!(
        boxes[2].y - (boxes[0].y + boxes[0].height) < 30.0,
        "the rows together: {boxes:?}"
    );
    let middle = |b: &rinch::embed::ElementBounds| b.y + b.height / 2.0;
    let rows_middle = (middle(&boxes[0]) + middle(&boxes[3])) / 2.0;
    let stage_tiles = seen_at(app, ".cstage-tiles");
    assert!(
        (rows_middle - middle(&stage_tiles)).abs() < 2.0,
        "in the middle of the stage: {boxes:?} {stage_tiles:?}"
    );
    assert_eq!(app.query_all(".ctile.voice.speaking").len(), 1, "Mira");
    let names: Vec<String> = (app.query_all(".ctile-name").into_iter())
        .map(|n| app.text(n))
        .collect();
    assert_eq!(names.last().map(String::as_str), Some("You"), "{names:?}");
    let off: usize = (app.query_all(".ctile-off").into_iter())
        .filter(|n| app.bounds(n.clone()).width > 0.0)
        .count();
    assert_eq!(off, 3, "Tomás muted, and Ada muted and deafened");

    let clock = reads_at(
        app,
        ".cctl-clock",
        "\u{25d6} \u{2068}standup\u{2069} \u{b7} 4:05",
    );
    let leave = reads_at(app, ".cctl.leave", "Leave");
    let bar = seen_at(app, ".cctl-bar");
    within(clock, bar, "the clock");
    within(leave, bar, "Leave");
    assert!(
        bar.y >= boxes[0].y + boxes[0].height,
        "the controls under the faces"
    );
    assert!(
        !shown(&on, ".cctl-leave-at .rinch-dropdown-menu"),
        "no End for everyone without the power"
    );
}

/// The controls hand on what they do: mute, deafen, the camera, Leave.
#[test]
fn the_controls_act() {
    let mut on = OnStandup::open(CallPowers::default());
    on.in_call(&standup(), 10);
    for title in ["Mute", "Deafen", "Turn the camera on"] {
        let button =
            on.w.app
                .query_all(".cctl-bar button")
                .into_iter()
                .find(|b| on.w.app.attribute(b, "title").as_deref() == Some(title))
                .unwrap_or_else(|| panic!("no {title}"));
        on.w.app.click_on(&button);
        on.w.app.settle();
    }
    on.w.app.click_on(".cctl.leave");
    on.w.app.settle();
    assert_eq!(
        on.acts(),
        [
            Act::Mute(true),
            Act::Deafen(true),
            Act::Camera(true),
            Act::Leave
        ]
    );
}

/// ▾ by the microphone: the microphones then the speakers, the one in
/// use ticked; choosing one switches to it.
#[test]
fn the_device_menu_lists_and_switches() {
    let mut on = OnStandup::open(CallPowers::default());
    on.in_call(&standup(), 10);
    let ui = on.w.state.social.call;
    ui.devices.set(DeviceLists {
        microphones: vec![
            device("mic-1", "Desk microphone"),
            device("mic-2", "USB headset"),
        ],
        cameras: vec![device("cam-1", "Front camera")],
        speakers: vec![device("out-1", "Speakers")],
    });
    ui.choice.update(|c| c.microphone = Some("mic-1".into()));
    on.w.app.click_on(".cctl-chev");
    on.w.app.settle();
    let app = &on.w.app;
    let menu = open_menu(app);
    for title in ["Microphone", "Speaker"] {
        within(reads_at(app, ".cmenu-t", title), menu, title);
    }
    for name in ["Desk microphone", "USB headset", "Speakers"] {
        within(reads_at(app, ".cmenu-item", name), menu, name);
    }
    let picked: Vec<String> = (app.query_all(".cmenu-item.pick").into_iter())
        .filter(|n| app.bounds(n.clone()).width > 0.0)
        .map(|n| app.text(n))
        .collect();
    assert_eq!(
        picked.len(),
        2,
        "the microphone and the speaker: {picked:?}"
    );
    assert!(picked[0].contains("Desk microphone"), "{picked:?}");
    assert!(picked[1].contains("System default"), "{picked:?}");
    let chevron = seen_at(app, ".cctl-chev");
    assert!(
        menu.y + menu.height <= chevron.y + 1.0,
        "above the button: {menu:?} {chevron:?}"
    );

    let headset = (app.query_all(".cmenu-item").into_iter())
        .find(|n| app.text(n).contains("USB headset"))
        .unwrap();
    on.w.app.click_on(&headset);
    on.w.app.settle();
    assert_eq!(
        on.acts(),
        [Act::ListDevices, Act::Microphone(Some("mic-2".into()))]
    );
}

/// ⋯ on someone's tile, for a moderator: their name, then mute and
/// deafen for everyone, Move to while the group has another call channel,
/// and Remove from call in red last.
#[test]
fn a_moderator_acts_on_a_tile() {
    let mut on = OnStandup::open(everything());
    on.in_call(&standup(), 10);
    let mores = on.w.app.query_all(".ctile-more-btn");
    assert_eq!(mores.len(), 3, "on each other tile, not one's own");
    on.w.app.click_on(&mores[1]);
    on.w.app.settle();
    let menu = open_menu(&on.w.app);
    assert_eq!(
        items(&on),
        [
            "Mute for everyone",
            "Deafen for everyone",
            "Remove from call"
        ],
        "no Move to with nowhere to move to"
    );
    let remove = (on.w.app.query_all(".cmenu-item.stop").into_iter())
        .map(|n| on.w.app.bounds(n))
        .find(|b| b.width > 0.0)
        .expect("Remove shown");
    within(remove, menu, "Remove");
    click_item(&mut on, "Mute for everyone");
    assert_eq!(
        on.acts(),
        [Act::Moderate {
            user: "tomas@sonic.example".into(),
            what: Moderation::ServerMute(true),
        }]
    );

    // Another call channel in the group: Move to lists it once one may
    // move people there too (`call:move` in both, §9.6).
    let group = on.w.state.social.places.with(|(_, places)| {
        let standup = places.iter().find(|p| place_ref(p) == on.standup).unwrap();
        standup.place.group.clone()
    });
    let mut other = None;
    on.w.state.social.places.update(|(_, places)| {
        let p = (places.iter_mut())
            .find(|p| p.place.group == group && place_ref(p) != on.standup)
            .expect("another channel in the group");
        p.place.object["type"] = serde_json::json!("call");
        other = Some((p.name.clone(), p.place.id.clone()));
    });
    let (name, id) = other.unwrap();
    on.w.app.settle();
    on.w.app.click_on(&mores[1]);
    on.w.app.settle();
    assert!(
        !items(&on).iter().any(|i| i.starts_with("Move to")),
        "no Move to a channel one may not move people into"
    );
    on.w.app.click_on(&mores[1]);
    on.w.app.settle();
    on.w.state.social.places.update(|(_, places)| {
        for p in places.iter_mut().filter(|p| p.place.id == id) {
            p.call_powers.move_out = true;
        }
    });
    on.w.app.settle();
    on.w.app.click_on(&mores[1]);
    on.w.app.settle();
    click_item(&mut on, "Move to \u{25b8}");
    let title = postrinch_model::name_for_window(&name);
    assert_eq!(items(&on), std::slice::from_ref(&title));
    click_item(&mut on, &title);
    let to = crate::call_ui::channel_id(&id).unwrap().to_owned();
    assert_eq!(
        on.acts(),
        [Act::Moderate {
            user: "tomas@sonic.example".into(),
            what: Moderation::Move { to },
        }]
    );
}

/// The group's owner is never a moderator's target (§9.6): their tile
/// has no ⋯.
#[test]
fn the_group_owner_tile_offers_no_moderator_actions() {
    let mut on = OnStandup::open(everything());
    on.w.state.social.places.update(|(_, places)| {
        for p in places.iter_mut().filter(|p| place_ref(p) == on.standup) {
            p.group_owner = Some("Mira@forumall.example".into());
        }
    });
    on.in_call(&standup(), 10);
    assert_eq!(
        on.w.app.query_all(".ctile-more-btn").len(),
        2,
        "on Tomás's and Ada's tiles, not Mira's"
    );
}

/// The items of the menu open now.
fn items(on: &OnStandup) -> Vec<String> {
    let app = &on.w.app;
    (app.query_all(".cmenu-item").into_iter())
        .filter(|n| app.bounds(n.clone()).width > 0.0)
        .map(|n| app.text(n))
        .collect()
}

fn click_item(on: &mut OnStandup, text: &str) {
    let item = (on.w.app.query_all(".cmenu-item").into_iter())
        .find(|n| on.w.app.bounds(n.clone()).width > 0.0 && on.w.app.text(n) == text)
        .unwrap_or_else(|| panic!("no {text} in the menu"));
    on.w.app.click_on(&item);
    on.w.app.settle();
}

/// With the power to end the call, Leave opens Leave or End for
/// everyone.
#[test]
fn leave_offers_end_for_everyone_to_who_may() {
    let mut on = OnStandup::open(everything());
    on.in_call(&standup(), 10);
    on.w.app.click_on(".cctl.leave");
    on.w.app.settle();
    let app = &on.w.app;
    let menu = open_menu(app);
    let leave = reads_at(app, ".cmenu-item", "Leave");
    let end = reads_at(app, ".cmenu-item", "End for everyone");
    within(leave, menu, "Leave");
    within(end, menu, "End");
    assert!(end.y > leave.y, "End under Leave");
    let end = (app.query_all(".cmenu-item").into_iter())
        .find(|n| app.text(n) == "End for everyone")
        .unwrap();
    on.w.app.click_on(&end);
    on.w.app.settle();
    assert_eq!(on.acts(), [Act::EndForEveryone]);
}

/// Cameras on: a grid of tiles filling the stage, columns as needed; the
/// layout button shows.
#[test]
fn cameras_lay_out_a_grid() {
    let mut on = OnStandup::open(CallPowers::default());
    on.in_call(&crowd(3), 10);
    let app = &on.w.app;
    let stage = seen_at(app, ".cstage-tiles");
    let tiles = app.query_all(".ctile.video");
    assert_eq!(tiles.len(), 4);
    let boxes: Vec<_> = tiles.iter().map(|t| within_seen(app, t, stage)).collect();
    apart(&boxes, "the tiles");
    assert!((boxes[0].y - boxes[1].y).abs() < 1.0, "two to a row");
    assert!(
        boxes[2].y > boxes[0].y + boxes[0].height,
        "then the next row"
    );
    assert!(boxes[0].width > 300.0, "filling the stage: {:?}", boxes[0]);
    let layout = (app.query_all(".cctl-bar button").into_iter())
        .find(|b| app.attribute(b, "title").as_deref() == Some("The speaker on the stage"));
    assert!(layout.is_some_and(|b| app.bounds(b).width > 0.0));
}

/// Past six: the speaker large, a strip of five under, oneself last, and
/// +N for the rest.
#[test]
fn past_six_the_speaker_takes_the_stage() {
    let mut on = OnStandup::open(CallPowers::default());
    let mut people = crowd(8);
    people[2] = Person::new("tomas@sonic.example").camera().speaking();
    on.in_call(&people, 10);
    let app = &on.w.app;
    let focus = seen_at(app, ".cspk-focus");
    let strip = seen_at(app, ".cstrip");
    assert!(focus.height > strip.height * 2.0, "the speaker large");
    assert!(strip.y >= focus.y + focus.height - 1.0, "the strip under");
    let ones = app.query_all(".cstrip-one");
    assert_eq!(ones.len(), 5);
    let more = reads_at(app, ".ctile-plus", "+3");
    within(more, strip, "+N");
    assert!(
        app.text(".cspk-focus").contains("tomas"),
        "the one speaking: {}",
        app.text(".cspk-focus")
    );
    assert_eq!(on.w.state.social.call.choices.get().chosen, None::<Layout>);
}

/// What the call says about one's camera shows over the stage, with ×.
#[test]
fn notices_show_over_the_stage() {
    let mut on = OnStandup::open(CallPowers::default());
    on.in_call(&standup(), 10);
    let mut seen = on.w.state.social.call.view.get().unwrap();
    seen.notices = vec![Notice::VideoLimit];
    on.w.state.social.call.view.set(Some(seen));
    on.w.app.settle();
    let app = &on.w.app;
    let banner = reads_at(
        app,
        ".cstage-banner",
        "Your camera stays off: the call has as many cameras on as it allows.",
    );
    let tiles = seen_at(app, ".cstage-tiles");
    assert!(banner.y + banner.height <= tiles.y + 1.0, "over the stage");
    on.w.app.click_on(".cstage-x");
    on.w.app.settle();
    assert_eq!(on.acts(), [Act::Dismiss]);
}

/// After the call, the channel says how it ended.
#[test]
fn the_channel_says_how_the_call_ended() {
    let mut on = OnStandup::open(CallPowers::default());
    on.in_call(&standup(), 10);
    let ui = on.w.state.social.call;
    ui.clear();
    ui.ended.update(|e| {
        e.insert(
            on.standup.clone(),
            "The call ended at 10:42, after 42 minutes".into(),
        );
    });
    on.w.app.settle();
    let app = &on.w.app;
    let line = reads_at(
        app,
        ".scall b",
        "No call in \u{2068}standup\u{2069} right now",
    );
    let ended = reads_at(
        app,
        ".scall-ended",
        "The call ended at 10:42, after 42 minutes",
    );
    let start = reads_at(app, ".scall-go", "Start a call");
    assert!(
        ended.y > line.y && start.y > ended.y,
        "{line:?} {ended:?} {start:?}"
    );
}

/// The menu open now: closed ones are in the window too, of no size.
fn open_menu(app: &rinch::testing::TestApp) -> rinch::embed::ElementBounds {
    (app.query_all(".rinch-dropdown-menu__dropdown").into_iter())
        .map(|n| app.bounds(n))
        .find(|b| b.width > 0.0 && b.height > 0.0)
        .expect("a menu open")
}

fn device(id: &str, name: &str) -> Device {
    Device {
        id: id.into(),
        name: name.into(),
    }
}
