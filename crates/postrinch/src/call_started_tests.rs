use postrinch_store::PlaceRef;
use rinch::testing::TestApp;

use super::*;
use crate::call_ui::{Live, Origin};

/// A call Mira started in `channel`, `ms` after the epoch.
fn started(channel: &str, ms: i64) -> CallStarted {
    CallStarted {
        place: PlaceRef {
            account: "ada@ofscp.example".into(),
            id: format!("https://ofscp.example/api/groups/g/channels/{channel}"),
        },
        place_name: channel.into(),
        group_name: Some("Rust Audio".into()),
        call: format!("call_{ms}"),
        started_by: "mira@forumall.example".into(),
        started_at: ms,
        view: "home".into(),
    }
}

fn window() -> (State, TestApp) {
    let state = State::with(crate::appearance::Settings::default());
    let app = TestApp::builder(|__scope| rsx! { div {} }).mount();
    (state, app)
}

#[test]
fn the_card_is_of_the_newest_call_not_put_off() {
    let (state, _app) = window();
    assert_eq!(card(state), None, "no call started");
    let (standup, jam) = (started("standup", 2), started("jam", 1));
    (state.social.call.started).set(vec![standup.clone(), jam.clone()]);
    assert_eq!(card(state), Some(standup.clone()));
    not_now(state, &standup);
    assert_eq!(card(state), Some(jam.clone()), "Not now closes it");
    // Told again, as each look for notices tells of every call going.
    (state.social.call.started).set(vec![standup.clone(), jam.clone()]);
    assert_eq!(card(state), Some(jam), "a call put off stays off");
}

#[test]
fn the_card_goes_when_its_call_ends() {
    let (state, _app) = window();
    (state.social.call.started).set(vec![started("standup", 1)]);
    assert!(card(state).is_some());
    state.social.call.started.set(Vec::new());
    assert_eq!(card(state), None);
}

#[test]
fn no_card_while_in_a_call_or_getting_ready_for_one() {
    let (state, _app) = window();
    let ui = state.social.call;
    let jam = started("jam", 1);
    ui.started.set(vec![jam.clone()]);
    ui.ready.set(Some(started("standup", 0).place));
    assert_eq!(card(state), None, "getting ready");
    ui.ready.set(None);
    ui.live.set(Some(Live {
        place: started("standup", 0).place,
        direct: false,
        since: None,
        join: 1,
        from: Origin {
            view: "home".into(),
            name: "standup".into(),
            group: None,
        },
    }));
    assert_eq!(card(state), None, "in a call");
    ui.live.set(None);
    assert_eq!(card(state), Some(jam), "free again, and still going");
}

#[test]
fn a_desktop_notice_tells_only_with_the_window_behind() {
    let prefs = NoticePrefs::default();
    assert!(tells(&prefs, false, false, true), "behind or hidden");
    assert!(
        !tells(&prefs, false, true, true),
        "in front: the card says it"
    );
    assert!(!tells(&prefs, true, false, true), "quiet hours");
    assert!(!tells(&prefs, false, false, false), "in a call");
    let off = NoticePrefs {
        social: false,
        ..NoticePrefs::default()
    };
    assert!(!tells(&off, false, false, true), "Social's notices off");
}

#[test]
fn what_the_card_and_a_notice_say() {
    let call = started("standup", 1);
    // Names are isolated, as every name the window shows.
    let (standup, rust) = (name_for_window("standup"), name_for_window("Rust Audio"));
    assert_eq!(line(&call), format!("\u{25d6} {standup} \u{b7} {rust}"));
    assert_eq!(
        notice(&call, "Mira", Shows::Everything),
        (
            "Mira started a call".to_owned(),
            format!("\u{25d6} {standup} in {rust}")
        )
    );
    assert_eq!(
        notice(&call, "Mira", Shows::WhoAndSubject).0,
        "Mira started a call"
    );
    assert_eq!(notice(&call, "Mira", Shows::Nothing).0, "A call started");
    let alone = CallStarted {
        group_name: None,
        ..call
    };
    assert_eq!(line(&alone), format!("\u{25d6} {standup}"));
}

#[test]
fn a_call_joined_or_got_ready_for_is_no_news_once_left() {
    let (state, _app) = window();
    put_off_joined(state);
    let ui = state.social.call;
    let (standup, jam) = (started("standup", 2), started("jam", 1));
    ui.started.set(vec![standup.clone(), jam.clone()]);
    ui.ready.set(Some(standup.place.clone()));
    ui.ready.set(None);
    assert_eq!(
        card(state),
        Some(jam.clone()),
        "standup's was got ready for"
    );
    // In jam's call before the look for notices told of it.
    ui.started.set(vec![standup.clone()]);
    ui.live.set(Some(Live {
        place: jam.place.clone(),
        direct: false,
        since: None,
        join: 1,
        from: Origin {
            view: "home".into(),
            name: "jam".into(),
            group: None,
        },
    }));
    ui.started.set(vec![standup, jam]);
    ui.live.set(None);
    assert_eq!(card(state), None, "jam's was joined");
}
