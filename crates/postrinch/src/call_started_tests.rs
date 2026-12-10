use postrinch_store::PlaceRef;
use rinch::testing::TestApp;

use super::*;
use crate::call_ui::{Live, Origin, Reach};

thread_local! {
    /// The bodies of the desktop notices shown, and of those closed.
    static NOTICES: RefCell<(Vec<String>, Vec<String>)> = const { RefCell::new((Vec::new(), Vec::new())) };
}

/// Nothing reached; each notice shown and closed kept in [`NOTICES`].
const KEPT: Reach = Reach {
    devices: |_, _| {},
    acting: |_| std::rc::Rc::new(|_| {}),
    join: |_, _, _| false,
    rejoin: |_, _, _, _| false,
    camera: |_| Box::pin(async { Err(postrinch_calls::DeviceProblem::Missing) }),
    screen: || Box::pin(async { Err(postrinch_calls::DeviceProblem::Refused) }),
    notice: |notice| {
        NOTICES.with(|n| n.borrow_mut().0.push(notice.body.clone()));
        Some(Box::new(move || {
            NOTICES.with(|n| n.borrow_mut().1.push(notice.body.clone()));
        }))
    },
};

/// The bodies of the notices shown, and of those closed, so far.
fn notices() -> (Vec<String>, Vec<String>) {
    NOTICES.with(|n| n.borrow().clone())
}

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
        with_me: false,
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
        lost: None,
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
        lost: None,
    }));
    ui.started.set(vec![standup, jam]);
    ui.live.set(None);
    assert_eq!(card(state), None, "jam's was joined");
}

/// The window behind, watching for calls started, with one notice shown
/// of each of standup's and jam's.
fn told_behind() -> (State, TestApp, CallStarted, CallStarted) {
    let (state, mut app) = window();
    state.social.call.reach.set(KEPT);
    app.window_focus(false);
    watch(state);
    let (standup, jam) = (started("standup", 2), started("jam", 1));
    (state.social.call.started).set(vec![standup.clone(), jam.clone()]);
    let (shown, closed) = notices();
    assert_eq!(shown.len(), 2, "one notice of each: {shown:?}");
    assert!(closed.is_empty());
    (state, app, standup, jam)
}

/// A notice's body for `call`, as `notice` says it.
fn body(call: &CallStarted) -> String {
    notice(call, "", Shows::Everything).1
}

#[test]
fn a_notice_closes_when_its_call_ends() {
    let (state, _app, standup, jam) = told_behind();
    state.social.call.started.set(vec![jam]);
    assert_eq!(notices().1, [body(&standup)]);
}

#[test]
fn a_notice_closes_on_not_now() {
    let (state, _app, standup, _jam) = told_behind();
    not_now(state, &standup);
    assert_eq!(notices().1, [body(&standup)]);
}

#[test]
fn a_notice_closes_when_its_call_is_joined_from_its_channel() {
    let (state, _app, _standup, jam) = told_behind();
    // Getting ready from the channel's own Join, not the card's.
    state.social.call.ready.set(Some(jam.place.clone()));
    assert_eq!(notices().1, [body(&jam)]);
}

#[test]
fn a_call_one_is_in_on_another_device_is_no_news() {
    let (state, _app, standup, jam) = told_behind();
    let joined = CallStarted {
        with_me: true,
        ..standup.clone()
    };
    (state.social.call.started).set(vec![joined, jam.clone()]);
    assert_eq!(notices().1, [body(&standup)], "its notice closes");
    assert_eq!(card(state), Some(jam.clone()));
    // Left there: still no news.
    (state.social.call.started).set(vec![standup, jam.clone()]);
    assert_eq!(card(state), Some(jam));
    let (state, _app) = window();
    let mine = CallStarted {
        with_me: true,
        ..started("standup", 3)
    };
    state.social.call.started.set(vec![mine]);
    assert_eq!(card(state), None, "no card for it, put off or not");
}

#[test]
fn only_calls_going_are_kept_put_off() {
    let (state, _app, standup, jam) = told_behind();
    not_now(state, &standup);
    not_now(state, &jam);
    state.social.call.started.set(vec![jam.clone()]);
    assert_eq!(
        state.social.call.not_now.get(),
        HashSet::from([jam.key()]),
        "standup's call ended"
    );
}
