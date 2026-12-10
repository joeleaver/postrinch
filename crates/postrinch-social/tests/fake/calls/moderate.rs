//! Moderating a channel's call over REST (§9.6), as the moderated
//! participant hears of it on its own line.

use postrinch_ofscp::ofscp_core::wire::CallScope;
use postrinch_ofscp::ofscp_core::ws::CallEndReason;
use postrinch_ofscp_fake::CallHosting;
use postrinch_social::{CallEnd, CallNews, Moderation, said};

use super::{join, news, room};
use crate::common::in_time;

#[tokio::test(flavor = "multi_thread")]
async fn a_moderator_mutes_moves_and_ends() {
    let r = room(CallHosting::mesh()).await;
    let (_ada, _ada_news) = join(&r.social, &r.ada, &r.voice).await;
    let (bob, mut bob_news) = join(&r.social, &r.bob, &r.voice).await;

    let mute = Moderation::ServerMute(true);
    in_time(r.social.moderate_call(&r.ada, &r.voice, &r.bob, mute))
        .await
        .expect("Ada mutes Bob");
    let (muted, by) = news(&mut bob_news, |n| match n {
        CallNews::Updated {
            participant, by, ..
        } if participant.server_muted => Some((participant, by)),
        _ => None,
    })
    .await;
    assert_eq!(muted.session, bob.session());
    assert_eq!(by.unwrap().to_string(), r.ada);
    assert!(bob.me().unwrap().server_muted);

    let move_to = Moderation::Move {
        to: r.lounge_id.to_string(),
    };
    in_time(r.social.moderate_call(&r.ada, &r.voice, &r.bob, move_to))
        .await
        .expect("Ada moves Bob");
    let moved = news(&mut bob_news, |n| match n {
        CallNews::Moved(session) => Some(session),
        _ => None,
    })
    .await;
    assert_eq!(bob.session(), moved.session);
    let CallScope::Channel { channel_id, .. } = bob.call().scope else {
        panic!("a channel's call");
    };
    assert_eq!(channel_id, r.lounge_id);

    in_time(r.social.end_call(&r.ada, &r.lounge))
        .await
        .expect("Ada ends the lounge's call");
    let end = news(&mut bob_news, |n| match n {
        CallNews::Ended(end) => Some(end),
        _ => None,
    })
    .await;
    // The host tells each participant it left `ended` before the call's
    // own end (§9.8), which says who ended it.
    let CallEnd::Ended { reason, by, .. } = end else {
        panic!("the call ended: {end:?}");
    };
    assert_eq!(reason, CallEndReason::Ended);
    assert_eq!(by.unwrap().to_string(), r.ada);
    assert!(bob.is_over());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_member_may_not_moderate_the_owner() {
    let r = room(CallHosting::mesh()).await;
    let (_ada, _ada_news) = join(&r.social, &r.ada, &r.voice).await;
    let (_bob, _bob_news) = join(&r.social, &r.bob, &r.voice).await;
    let error = in_time(
        r.social
            .moderate_call(&r.bob, &r.voice, &r.ada, Moderation::Remove),
    )
    .await
    .expect_err("Bob may not remove Ada");
    assert!(
        said(&error).contains("does not allow this"),
        "{}",
        said(&error)
    );
}
