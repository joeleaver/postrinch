//! The call card at the sidebar's foot (the calls mockup's "In another
//! channel" and "In Mail, with video"): it shows only while in a call and
//! away from its place, says the call's channel, group, clock and who
//! speaks, its buttons act on the call as the screen's do, in the
//! mockup's order, and a click on it, or on the video above it, goes back
//! to the call.

use postrinch_store::PlaceRef;

use crate::call_act::Act;
use crate::call_test_views::{Person, standup};
use crate::social_ui::{is_place, place_ref};
use crate::state::View;
use crate::ui::call_visual_window::OnStandup;
use crate::ui::social_visual_checks::*;
use crate::ui::social_visual_window::Window;

/// Rust Audio's general, beside standup.
fn general(on: &OnStandup) -> PlaceRef {
    let places = on.w.state.social.places.get().1;
    places
        .iter()
        .find(|p| p.name.ends_with("general"))
        .map(place_ref)
        .expect("Rust Audio lists general")
}

/// Mira's name, as the account in the call knows her.
fn mira(on: &OnStandup) -> String {
    let account = on.standup.account.clone();
    on.w.state.person_name(&account, "mira@forumall.example")
}

fn card_shown(w: &Window) -> bool {
    w.app
        .query(".ccard")
        .is_some_and(|c| w.app.bounds(&c).width > 0.0)
}

/// Wait until the window shows standup, with the call screen on it.
fn back_on_the_call(on: &mut OnStandup) {
    let standup = on.standup.clone();
    on.w.until("the call", move |w| {
        let shown = w.state.social.shown_place();
        w.state.view.get() == View::Social
            && shown.is_some_and(|p| is_place(&p, &standup))
            && w.app.query(".cstage").is_some()
    });
}

fn in_another_channel() -> OnStandup {
    let mut on = OnStandup::open(Default::default());
    on.in_call(&standup(), 10);
    assert!(on.w.app.query(".cstage").is_some(), "the call screen");
    assert!(!card_shown(&on.w), "no card on the call's own place");
    let general = general(&on);
    on.w.state.choose_social_tab(Some(general));
    on.w.until("general", |w| w.app.query(".cstage").is_none());
    on
}

#[test]
fn the_card_shows_away_from_the_call_and_says_where_it_is() {
    let on = in_another_channel();
    let card = seen_at(&on.w.app, ".ccard");
    within(card, seen_at(&on.w.app, ".social-sidebar"), "the card");
    let sidebar = seen_at(&on.w.app, ".social-sidebar");
    assert!(
        sidebar.y + sidebar.height - (card.y + card.height) < 16.0,
        "the card sits at the sidebar's foot: {card:?} in {sidebar:?}"
    );
    reads_at(&on.w.app, ".ccard-name", "\u{25d6} standup");
    reads_at(&on.w.app, ".ccard-line", "Rust Audio \u{b7} 0:1");
    let mira = mira(&on);
    reads_at(&on.w.app, ".ccard-line", &format!("{mira} speaking"));
    assert!(
        on.w.app.query(".ccard-vid").is_none(),
        "nobody's camera is on"
    );

    // Microphone, deafen, camera, then Leave, red, at the right.
    let buttons = on.w.app.query_all(".ccard-mini .ccard-btn");
    assert_eq!(buttons.len(), 4);
    let boxes: Vec<_> = (buttons.iter())
        .map(|b| seen(&on.w.app, b, "a card button"))
        .collect();
    apart(&boxes, "the card's buttons");
    assert!(boxes.windows(2).all(|w| w[0].x < w[1].x), "in a row");
    let leave = on.w.app.attribute(&buttons[3], "class").unwrap_or_default();
    assert!(leave.contains("leave"), "Leave is last: {leave}");
}

#[test]
fn the_cards_buttons_act_on_the_call() {
    let mut on = in_another_channel();
    for (nth, act) in [
        (0, Act::Mute(true)),
        (1, Act::Deafen(true)),
        (2, Act::Camera(true)),
        (3, Act::Leave),
    ] {
        let button = on.w.app.query_all(".ccard-mini .ccard-btn")[nth].clone();
        on.w.app.click_on(&button);
        on.w.app.settle();
        assert_eq!(on.acts(), [act]);
    }
    // What they show is the engine's, as on the call screen.
    on.w.state.social.call.view.update(|v| {
        if let Some(v) = v {
            v.me.muted = true;
            v.me.deafened = true;
        }
    });
    on.w.app.settle();
    let class = |nth: usize| {
        let b = on.w.app.query_all(".ccard-mini .ccard-btn")[nth].clone();
        on.w.app.attribute(&b, "class").unwrap_or_default()
    };
    assert!(class(0).contains("off") && class(1).contains("off"));
    let mic = on.w.app.query_all(".ccard-mini .ccard-btn")[0].clone();
    on.w.app.click_on(&mic);
    on.w.app.settle();
    assert_eq!(on.acts(), [Act::Mute(false)], "a press unmutes");
}

#[test]
fn a_click_on_the_card_goes_back_to_the_call() {
    let mut on = in_another_channel();
    on.w.app.click_on(".ccard-top");
    back_on_the_call(&mut on);
    assert!(!card_shown(&on.w), "the card goes once back");

    // From another view: back to Rust Audio, where it was joined.
    on.w.state.open_social_view(postrinch_commands::HOME);
    on.w.until("Home", card_shown);
    on.w.app.click_on(".ccard-top");
    back_on_the_call(&mut on);
}

#[test]
fn the_card_shows_in_mail_with_the_speakers_video_above_it() {
    let mut on = OnStandup::open(Default::default());
    on.in_call(
        &[
            Person::new("mira@forumall.example").camera().speaking(),
            Person::new("tomas@sonic.example").muted(),
        ],
        62,
    );
    on.w.state.view.set(View::Mail);
    on.w.until("Mail", |w| w.app.query(".ccard").is_some());
    let card = seen_at(&on.w.app, ".ccard");
    let sidebar = seen_at(&on.w.app, "nav.sidebar");
    within(card, sidebar, "the card in Mail");
    reads_at(&on.w.app, ".ccard-line", "1:0");
    let video = seen_at(&on.w.app, ".ccard-vid");
    let top = seen_at(&on.w.app, ".ccard-top");
    assert!(
        video.y + video.height <= top.y,
        "the video is above the card's words"
    );
    reads_at(&on.w.app, ".ccard-vid .ctile-name", &mira(&on));
    // No track has come: her face, as on her tile, not a dark box.
    seen_at(&on.w.app, ".ccard-vid .ccard-av");
    assert!(
        on.w.app.query(".ccard-vid .ctile-dark").is_none(),
        "no dark box while her track has not come"
    );

    on.w.app.click_on(".ccard-vid");
    back_on_the_call(&mut on);
}

#[test]
fn no_call_no_card() {
    let mut on = OnStandup::open(Default::default());
    on.w.state.view.set(View::Mail);
    on.w.app.settle();
    assert!(
        on.w.app.query(".ccard").is_none(),
        "no card while in no call"
    );
    on.w.state.view.set(View::Calendar);
    on.w.app.settle();
    assert!(on.w.app.query(".ccard").is_none());
    on.in_call(&standup(), 5);
    on.w.until("the card in Calendar", card_shown);
    within(
        seen_at(&on.w.app, ".ccard"),
        seen_at(&on.w.app, "nav.sidebar"),
        "the card in Calendar",
    );
    on.w.state.social.call.clear();
    on.w.app.settle();
    assert!(
        on.w.app.query(".ccard").is_none(),
        "the call over, the card goes"
    );
}

#[test]
fn writing_in_the_calls_channel_shows_the_card() {
    let mut on = OnStandup::open(Default::default());
    on.in_call(&standup(), 10);
    assert!(!card_shown(&on.w), "no card on the call screen");
    // "✎ New post" from the call's own channel: the writer takes the
    // pane, the place still standup, and the call goes to the card.
    on.w.state.new_post();
    on.w.until("the writer", |w| {
        w.app.query(".swr").is_some() && w.app.query(".cstage").is_none()
    });
    let standup = on.standup.clone();
    let shown = on.w.state.social.shown_place();
    assert!(
        shown.is_some_and(|p| is_place(&p, &standup)),
        "still on standup"
    );
    on.w.until("the card beside the writer", card_shown);
    on.w.app.click_on(".ccard-top");
    back_on_the_call(&mut on);
}

#[test]
fn no_card_while_getting_ready() {
    let mut on = OnStandup::open(Default::default());
    on.w.state.social.call.get_ready(on.standup.clone());
    on.w.app.settle();
    assert!(on.w.app.query(".ccard").is_none(), "getting ready, no card");
    let general = general(&on);
    on.w.state.choose_social_tab(Some(general));
    on.w.app.settle();
    assert!(on.w.app.query(".ccard").is_none(), "nor away from it");
}
