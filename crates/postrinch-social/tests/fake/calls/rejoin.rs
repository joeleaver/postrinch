//! Giving up on a line that does not come back, and joining its call
//! again after (`Social::rejoin_call`): a new participation in the same
//! call, and never a call started or rung again.

use std::time::Duration;

use postrinch_ofscp_fake::CallHosting;
use postrinch_social::{
    CallEnd, CallEvents, CallNews, JoinOptions, LiveOptions, Social, SocialError,
};
use tokio::time::Instant;

use super::comeback::{down, sessions, up};
use super::{Room, join, news, room};
use crate::common::in_time;
use crate::live::options;

/// How long a line tries to come back here, injected for the test.
const COMEBACK: Duration = Duration::from_secs(2);

/// The room's engine, its lines giving up after [`COMEBACK`].
fn giving_up(r: &Room) -> Social {
    let quick = LiveOptions {
        call_comeback: COMEBACK,
        ..options()
    };
    r.social.clone().with_live_options(quick)
}

/// Wait for the participation to end; how.
async fn ended(events: &mut CallEvents) -> CallEnd {
    news(events, |n| match n {
        CallNews::Ended(end) => Some(end),
        CallNews::Resumed { kept, .. } => panic!("came back (kept: {kept})"),
        _ => None,
    })
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn a_line_that_does_not_come_back_gives_up_in_time_and_says_why() {
    let r = room(CallHosting::mesh()).await;
    let social = giving_up(&r);
    let (ada, mut ada_news) = join(&social, &r.ada, &r.voice).await;
    let (_bob, _bob_news) = join(&r.social, &r.bob, &r.voice).await;
    let dropped = Instant::now();
    down(&r, &ada, &mut ada_news).await;

    let end = ended(&mut ada_news).await;
    let took = dropped.elapsed();
    assert!(
        took >= COMEBACK - Duration::from_millis(300),
        "gave up after {took:?}"
    );
    // No upper bound on the time, which a slow machine could trip: the
    // end being the comeback's own (`Lost`, not the host's grace ending
    // the participation) says it gave up, and `news` bounds the wait.
    let CallEnd::Lost(why) = &end else {
        panic!("ended otherwise: {end:?}");
    };
    assert!(why.ends_with("isn't answering."), "{why}");
    assert!(end.rejoinable(), "the call goes on without Ada");
    assert!(ada.is_over());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_call_given_up_on_is_joined_again_as_a_new_participation() {
    let r = room(CallHosting::mesh()).await;
    let social = giving_up(&r);
    let (ada, mut ada_news) = join(&social, &r.ada, &r.voice).await;
    let (bob, _bob_news) = join(&r.social, &r.bob, &r.voice).await;
    let call = ada.call().id;
    down(&r, &ada, &mut ada_news).await;
    assert!(ended(&mut ada_news).await.rejoinable());
    up(&r);

    let (again, _again_news) =
        in_time(social.rejoin_call(&r.ada, &r.voice, call.as_str(), JoinOptions::default()))
            .await
            .expect("Ada joins again");
    assert_eq!(again.call().id, call, "the same call");
    assert_ne!(again.session(), ada.session(), "a new participation");
    let held = sessions(&r, &call);
    assert!(held.contains(&again.session()) && held.contains(&bob.session()));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_call_that_ended_meanwhile_is_not_started_again() {
    let r = room(CallHosting::mesh()).await;
    let social = giving_up(&r);
    let (ada, mut ada_news) = join(&social, &r.ada, &r.voice).await;
    let call = ada.call().id;
    down(&r, &ada, &mut ada_news).await;
    ended(&mut ada_news).await;
    r.h.provider.end_call(&r.group, &r.voice_id);
    up(&r);

    let again =
        in_time(social.rejoin_call(&r.ada, &r.voice, call.as_str(), JoinOptions::default())).await;
    assert!(
        matches!(again, Err(SocialError::CallOver)),
        "{:?}",
        again.err()
    );
    let going = in_time(social.read_call(&r.ada, &r.voice))
        .await
        .expect("read");
    assert!(going.is_none(), "no call was started: {going:?}");
}
