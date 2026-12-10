//! The card of a call someone started (the calls mockup's "Call
//! started"): at the sidebar's foot, in every mode, it says who started
//! the call and where, with Not now and then Join at the right; Not now
//! closes it, Join opens Getting ready on the call's channel, and it goes
//! when the call ends, or while the person is in a call.

use postrinch_commands::CallStarted;
use postrinch_store::PlaceRef;

use crate::call_test_views::standup as people;
use crate::social_people::{Known, key};
use crate::social_ui::{is_place, place_ref};
use crate::state::View;
use crate::ui::call_visual_window::OnStandup;
use crate::ui::social_visual_checks::*;
use crate::ui::social_visual_window::Window;
use postrinch_model::name_for_window;

const MIRA: &str = "mira@forumall.example";

/// Rust Audio open on general, beside standup, with nobody in a call.
fn on_general() -> OnStandup {
    let mut on = OnStandup::open(Default::default());
    let general = (on.w.state.social.places.get().1)
        .iter()
        .find(|p| p.name.ends_with("general"))
        .map(place_ref)
        .expect("Rust Audio lists general");
    on.w.state.choose_social_tab(Some(general));
    on.w.until("general", |w| w.app.query(".scall").is_none());
    on
}

/// The call Mira started in standup, as the look for notices tells of it.
fn miras_call(on: &OnStandup) -> CallStarted {
    CallStarted {
        place: on.standup.clone(),
        place_name: "standup".into(),
        group_name: Some("Rust Audio".into()),
        call: "call_1".into(),
        started_by: MIRA.into(),
        started_at: 1,
        view: on.w.state.social.open.get(),
        with_me: false,
    }
}

fn shown(w: &Window) -> bool {
    w.app
        .query(".ccard-ring")
        .is_some_and(|c| w.app.bounds(&c).width > 0.0)
}

fn started(on: &mut OnStandup) -> CallStarted {
    let call = miras_call(on);
    on.w.state.social.call.started.set(vec![call.clone()]);
    on.w.until("the card", shown);
    call
}

#[test]
fn the_card_sits_at_the_sidebars_foot_and_says_who_and_where() {
    let mut on = on_general();
    assert!(!shown(&on.w), "no call started, no card");
    let call = started(&mut on);
    let card = seen_at(&on.w.app, ".ccard-ring");
    let sidebar = seen_at(&on.w.app, ".social-sidebar");
    within(card, sidebar, "the card");
    assert!(
        sidebar.y + sidebar.height - (card.y + card.height) < 16.0,
        "the card sits at the sidebar's foot: {card:?} in {sidebar:?}"
    );
    let mira = on.w.state.person_name(&on.standup.account, MIRA);
    reads_at(
        &on.w.app,
        ".cstart-title",
        &format!("{mira} started a call"),
    );
    reads_at(&on.w.app, ".cstart-line", &crate::call_started::line(&call));
    seen_at(&on.w.app, ".cstart-av");

    // Not now, then Join, the confirming one, at the right.
    let buttons = on.w.app.query_all(".cstart-acts .cstart-btn");
    assert_eq!(buttons.len(), 2);
    let boxes: Vec<_> = (buttons.iter())
        .map(|b| seen(&on.w.app, b, "a card button"))
        .collect();
    apart(&boxes, "the card's buttons");
    assert!(boxes[0].x < boxes[1].x, "in a row");
    assert_eq!(on.w.app.text(&buttons[0]).trim(), "Not now");
    assert_eq!(on.w.app.text(&buttons[1]).trim(), "Join");
    let join = on.w.app.attribute(&buttons[1], "class").unwrap_or_default();
    assert!(join.contains("answer"), "Join is filled: {join}");
}

#[test]
fn the_card_says_the_starters_name_once_it_is_known() {
    let mut on = on_general();
    // Someone whose profile is not read yet: their handle, until it is.
    let zed = "zed@forumall.example";
    let call = CallStarted {
        started_by: zed.into(),
        ..miras_call(&on)
    };
    on.w.state.social.call.started.set(vec![call]);
    on.w.until("the card", shown);
    let handle = on.w.state.person_name(&on.standup.account, zed);
    reads_at(
        &on.w.app,
        ".cstart-title",
        &format!("{handle} started a call"),
    );
    let account = on.standup.account.clone();
    on.w.state.social.people.update(|p| {
        let known = Known {
            name: Some("Zed Quill".into()),
            ..Known::default()
        };
        p.insert(key(&account, zed), known);
    });
    on.w.app.settle();
    let named = format!("{} started a call", name_for_window("Zed Quill"));
    assert_ne!(handle, name_for_window("Zed Quill"));
    reads_at(&on.w.app, ".cstart-title", &named);
}

#[test]
fn not_now_closes_the_card_and_the_call_stays_joinable() {
    let mut on = on_general();
    started(&mut on);
    let not_now = on.w.app.query_all(".cstart-acts .cstart-btn")[0].clone();
    on.w.app.click_on(&not_now);
    on.w.until("no card", |w| !shown(w));
    assert_eq!(on.w.state.social.call.ready.get(), None, "nothing joined");
    // Told of again by the next look: still off.
    let call = miras_call(&on);
    on.w.state.social.call.started.set(vec![call]);
    on.w.app.settle();
    assert!(!shown(&on.w), "put off stays off");
}

#[test]
fn join_opens_getting_ready_on_the_calls_channel_from_mail() {
    let mut on = on_general();
    on.w.state.view.set(View::Mail);
    on.w.app.settle();
    started(&mut on);
    within(
        seen_at(&on.w.app, ".ccard-ring"),
        seen_at(&on.w.app, "nav.sidebar"),
        "the card in Mail",
    );
    on.w.app.click_on(one(&on.w.app, ".cstart-btn.answer"));
    let standup: PlaceRef = on.standup.clone();
    on.w.until("getting ready on standup", move |w| {
        w.state.view.get() == View::Social
            && w.state
                .social
                .shown_place()
                .is_some_and(|p| is_place(&p, &standup))
            && w.app.query(".cready").is_some()
    });
    assert_eq!(on.w.state.social.call.ready.get(), Some(on.standup.clone()));
    assert!(!shown(&on.w), "the card goes once joined");
}

#[test]
fn the_card_goes_when_the_call_ends() {
    let mut on = on_general();
    started(&mut on);
    on.w.state.social.call.started.set(Vec::new());
    on.w.until("no card", |w| !shown(w));
}

/// A call Mira started in general, as `miras_call` is in standup.
fn in_general(on: &OnStandup) -> CallStarted {
    let general = on.w.state.social.tab.get().expect("general is open");
    CallStarted {
        place: general,
        place_name: "general".into(),
        call: "call_2".into(),
        ..miras_call(on)
    }
}

#[test]
fn no_card_while_in_a_call_and_none_for_it_once_left() {
    let mut on = on_general();
    let elsewhere = in_general(&on);
    on.in_call(&people(), 10);
    let call = miras_call(&on);
    (on.w.state.social.call.started).set(vec![call, elsewhere]);
    on.w.app.settle();
    assert!(!shown(&on.w), "in a call: no card");
    on.w.state.social.call.clear();
    on.w.until("the card", shown);
    reads_at(&on.w.app, ".cstart-line", "general");
    assert_eq!(on.w.app.query_all(".ccard-ring").len(), 1, "one card");
}

#[test]
fn with_the_window_behind_a_desktop_notice_tells_and_joins() {
    let mut on = on_general();
    on.w.app.window_focus(false);
    let call = started(&mut on);
    let notices = on.notices();
    assert_eq!(notices.len(), 1, "one notice");
    let mira = on.w.state.person_name(&on.standup.account, MIRA);
    assert_eq!(notices[0].title, format!("{mira} started a call"));
    // Told again by the next look: no second notice.
    on.w.state.social.call.started.set(vec![call.clone()]);
    on.w.app.settle();
    assert!(on.notices().is_empty(), "each call once");
    // Join on the notice: Getting ready on standup.
    (notices[0].join)();
    let standup = on.standup.clone();
    on.w.until("getting ready on standup", move |w| {
        w.state
            .social
            .shown_place()
            .is_some_and(|p| is_place(&p, &standup))
            && w.app.query(".cready").is_some()
    });
}

#[test]
fn with_the_window_in_front_only_the_card_tells() {
    let mut on = on_general();
    on.w.app.window_focus(true);
    started(&mut on);
    assert!(on.notices().is_empty(), "no desktop notice in front");
}
