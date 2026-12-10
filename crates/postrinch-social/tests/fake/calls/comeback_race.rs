//! What changes between the comeback's read and its join (§9.3: a
//! `resume` naming an ended session joins anew), and what the host
//! refuses meanwhile.
//!
//! The read's answer is worked out when it is asked and held back while
//! the test changes the call, so the join is sent on a read that no
//! longer holds.

use std::time::Duration;

use postrinch_ofscp::ofscp_core::ws::ParticipantLeftReason;
use postrinch_ofscp_fake::{CallHosting, Hold};
use postrinch_social::{CallEnd, CallEvents, CallHandle, CallNews, NotBack};

use super::comeback::{
    direct, dropped, ended, gone, not_back, phone, phone_joins, sessions, voice,
};
use super::direct::{calling, ring};
use super::{GRACE, Room, join, news, room};
use crate::common::in_time;

/// Drop `handle`'s line and hold back its read of the call, once it has
/// reconnected and asked.
async fn read_held(r: &Room, handle: &CallHandle, events: &mut CallEvents) -> Hold {
    let hold = r.h.provider.faults().hold_answers_ending("/call");
    assert!(r.h.provider.close_call_connection(&handle.session(), 1001));
    dropped(events).await;
    in_time(hold.caught(1)).await;
    hold
}

/// Wait for the line to come back; whether it kept its session.
async fn resumed(events: &mut CallEvents) -> bool {
    news(events, |n| match n {
        CallNews::Resumed { kept, .. } => Some(kept),
        CallNews::Ended(end) => panic!("did not come back: {end:?}"),
        _ => None,
    })
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn a_join_that_starts_a_call_in_the_empty_room_leaves_it() {
    let r = room(CallHosting::mesh()).await;
    let (ada, mut ada_news) = join(&r.social, &r.ada, &r.voice).await;
    let call = ada.call().id;
    let hold = read_held(&r, &ada, &mut ada_news).await;
    // The call ends after the read: past the grace, its only participant
    // is gone.
    ended(&r, &call, &ada.session()).await;
    drop(hold);

    assert_eq!(not_back(&mut ada_news).await, NotBack::CallEnded);
    gone(&r.social, &r.ada, &r.voice).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_join_that_comes_to_a_call_begun_since_leaves_it() {
    let r = room(CallHosting::mesh()).await;
    let (ada, mut ada_news) = join(&r.social, &r.ada, &r.voice).await;
    let call = ada.call().id;
    let hold = read_held(&r, &ada, &mut ada_news).await;
    ended(&r, &call, &ada.session()).await;
    let (bob, _bob_news) = join(&r.social, &r.bob, &r.voice).await;
    assert_ne!(bob.call().id, call, "Bob began another call");
    drop(hold);

    assert_eq!(not_back(&mut ada_news).await, NotBack::CallEnded);
    in_time(async {
        while sessions(&r, &bob.call().id).len() != 1 {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await;
    assert_eq!(sessions(&r, &bob.call().id), [bob.session()]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_channel_join_that_comes_back_anew_leaves() {
    let r = room(CallHosting::mesh()).await;
    let (laptop, mut laptop_news) = join(&r.social, &r.ada, &r.voice).await;
    let (bob, _bob_news) = join(&r.social, &r.bob, &r.voice).await;
    let call = laptop.call().id;
    let (phone, _phone_events) = phone(&r).await;
    let hold = read_held(&r, &laptop, &mut laptop_news).await;
    // The phone takes the session over after the read: the join comes to
    // the same call anew, which in a channel may as well be a removal or
    // a session past its grace, so the line does not stay.
    phone_joins(&phone, voice(&r)).await;
    ended(&r, &call, &laptop.session()).await;
    drop(hold);

    assert_eq!(not_back(&mut laptop_news).await, NotBack::Out);
    in_time(async {
        while sessions(&r, &call) != [bob.session()] {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_direct_call_taken_back_from_another_device_stays() {
    let (r, mut bob_told, dm) = calling().await;
    let (laptop, mut laptop_news, ringing) = ring(&r, &mut bob_told, &dm).await;
    let (bob, _bob_news) = in_time(r.social.answer_call(
        &r.bob,
        &ringing,
        postrinch_social::JoinOptions::default(),
    ))
    .await
    .expect("Bob answers");
    let call = laptop.call().id;
    let (phone, _phone_events) = phone(&r).await;
    let hold = read_held(&r, &laptop, &mut laptop_news).await;
    let on_phone = phone_joins(&phone, direct(&dm)).await;
    ended(&r, &call, &laptop.session()).await;
    drop(hold);

    // Only the user's own devices swap a direct call's session; leaving
    // would end the call for Bob too.
    assert!(!resumed(&mut laptop_news).await, "a new session");
    assert_eq!(laptop.call().id, call);
    let left = sessions(&r, &call);
    assert_eq!(left.len(), 2, "{left:?}");
    assert!(left.contains(&laptop.session()) && left.contains(&bob.session()));
    assert!(!left.contains(&on_phone));
    assert!(!bob.is_over(), "Bob's call goes on");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_busy_host_is_waited_for() {
    let r = room(CallHosting::mesh()).await;
    let (ada, mut ada_news) = join(&r.social, &r.ada, &r.voice).await;
    let faults = r.h.provider.faults();
    faults.answer_ending("/call", 429, Some("too_many_requests"));
    assert!(r.h.provider.close_call_connection(&ada.session(), 1001));
    dropped(&mut ada_news).await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert!(!ada.is_over(), "still coming back");
    faults.answer_as_usual();

    assert!(resumed(&mut ada_news).await, "the session was kept");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refusal_ends_the_comeback() {
    let r = room(CallHosting::mesh()).await;
    let (ada, mut ada_news) = join(&r.social, &r.ada, &r.voice).await;
    r.h.provider
        .faults()
        .answer_ending("/call", 403, Some("forbidden"));
    assert!(r.h.provider.close_call_connection(&ada.session(), 1001));
    dropped(&mut ada_news).await;

    let end = news(&mut ada_news, |n| match n {
        CallNews::Ended(end) => Some(end),
        CallNews::Resumed { .. } => panic!("came back past a refusal"),
        _ => None,
    })
    .await;
    let CallEnd::Lost(why) = end else {
        panic!("ended otherwise: {end:?}");
    };
    assert!(
        !why.contains("did not come back"),
        "ended by the refusal: {why}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn leave_pressed_while_coming_back_leaves_without_resuming() {
    let r = room(CallHosting::mesh()).await;
    let (ada, mut ada_news) = join(&r.social, &r.ada, &r.voice).await;
    let (bob, _bob_news) = join(&r.social, &r.bob, &r.voice).await;
    let call = ada.call().id;
    let held = ada.session();
    // The read finds the session still there, so the join resumes it; the
    // user leaves before that answer comes.
    let hold = read_held(&r, &ada, &mut ada_news).await;
    in_time(ada.leave()).await.expect("Ada leaves");
    drop(hold);

    let end = news(&mut ada_news, |n| match n {
        CallNews::Ended(end) => Some(end),
        CallNews::Resumed { .. } => panic!("told resumed after leaving"),
        _ => None,
    })
    .await;
    let by_hand = CallEnd::Left {
        reason: ParticipantLeftReason::Left,
        by: None,
    };
    assert_eq!(end, by_hand);
    assert!(ada.is_over());
    // Left at once, not by the host's grace running out.
    let left = async {
        while sessions(&r, &call) != [bob.session()] {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    };
    let at_once = tokio::time::timeout(GRACE / 2, left).await;
    assert!(
        at_once.is_ok(),
        "{held:?} is still in {:?}",
        sessions(&r, &call)
    );
}

/// Wait for `events` to tell the participation ended as the user's own
/// leave, and never that it came back.
async fn left_by_hand(events: &mut CallEvents) {
    let end = news(events, |n| match n {
        CallNews::Ended(end) => Some(end),
        CallNews::Resumed { .. } => panic!("told resumed after leaving"),
        _ => None,
    })
    .await;
    let by_hand = CallEnd::Left {
        reason: ParticipantLeftReason::Left,
        by: None,
    };
    assert_eq!(end, by_hand);
}

#[tokio::test(flavor = "multi_thread")]
async fn leave_pressed_while_a_busy_host_is_tried_again_ends_as_left() {
    let r = room(CallHosting::mesh()).await;
    let (ada, mut ada_news) = join(&r.social, &r.ada, &r.voice).await;
    let faults = r.h.provider.faults();
    faults.answer_ending("/call", 429, Some("too_many_requests"));
    assert!(r.h.provider.close_call_connection(&ada.session(), 1001));
    dropped(&mut ada_news).await;
    // Tries are being made, and answered busy.
    tokio::time::sleep(Duration::from_millis(500)).await;
    in_time(ada.leave()).await.expect("Ada leaves");
    faults.answer_as_usual();

    left_by_hand(&mut ada_news).await;
    assert!(ada.is_over());
}

#[tokio::test(flavor = "multi_thread")]
async fn leave_pressed_while_tries_fail_ends_as_left_at_once() {
    let r = room(CallHosting::mesh()).await;
    let (ada, mut ada_news) = join(&r.social, &r.ada, &r.voice).await;
    // Every try fails to sign in, and would go on failing for the whole
    // comeback.
    r.h.provider.faults().refuse_ws_auth(true);
    assert!(r.h.provider.close_call_connection(&ada.session(), 1001));
    dropped(&mut ada_news).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    in_time(ada.leave()).await.expect("Ada leaves");

    // Well before the comeback's minute is up: bounded by half of it, so
    // a slow machine is not taken for a comeback that went on.
    let half = crate::live::options().call_comeback / 2;
    let at_once = tokio::time::timeout(half, left_by_hand(&mut ada_news)).await;
    assert!(at_once.is_ok(), "the comeback went on after Leave");
    assert!(ada.is_over());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_channel_no_longer_seen_puts_the_user_out_of_its_call() {
    let r = room(CallHosting::mesh()).await;
    let (ada, mut ada_news) = join(&r.social, &r.ada, &r.voice).await;
    // The channel was deleted, or Ada may no longer see it (§10): the
    // call may go on for the others, without her, and she can't rejoin.
    r.h.provider
        .faults()
        .answer_ending("/call", 404, Some("not_found"));
    assert!(r.h.provider.close_call_connection(&ada.session(), 1001));
    dropped(&mut ada_news).await;

    assert_eq!(not_back(&mut ada_news).await, NotBack::NoAccess);
}
