//! What a host refuses (§9.3, §9.5), told in words.

use postrinch_ofscp::ofscp_core::wire::CallLimits;
use postrinch_ofscp_fake::CallHosting;
use postrinch_social::{JoinOptions, SelfChange, SocialError, said};

use super::{add, join, room};
use crate::common::{PASSWORD, channel_uri, home, in_time};

#[tokio::test(flavor = "multi_thread")]
async fn a_full_call_is_refused_in_words() {
    let two = CallHosting {
        limits: CallLimits {
            max_participants: 2,
            max_video_tracks: 1,
        },
        ..CallHosting::mesh()
    };
    let r = room(two).await;
    let cyd = r.h.provider.add_user("cyd", PASSWORD);
    r.h.provider.add_member(&r.group, &cyd, "member");
    add(&r.social, &cyd.to_string()).await;
    let (_ada, _ada_news) = join(&r.social, &r.ada, &r.voice).await;
    let (_bob, _bob_news) = join(&r.social, &r.bob, &r.voice).await;
    let refused = in_time(
        r.social
            .join_call(&cyd.to_string(), &r.voice, JoinOptions::default()),
    )
    .await;
    let Err(error) = refused else {
        panic!("the call is full");
    };
    assert!(
        said(&error).starts_with("This call is full"),
        "{}",
        said(&error)
    );
    assert!(!error.worth_retrying());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_camera_past_the_video_limit_is_refused() {
    let one_camera = CallHosting {
        limits: CallLimits {
            max_participants: 8,
            max_video_tracks: 1,
        },
        ..CallHosting::mesh()
    };
    let r = room(one_camera).await;
    let camera = JoinOptions {
        camera: Some(true),
        ..JoinOptions::default()
    };
    let (ada, _ada_news) = in_time(r.social.join_call(&r.ada, &r.voice, camera))
        .await
        .unwrap();
    assert!(ada.me().unwrap().camera);
    let (bob, _bob_news) = join(&r.social, &r.bob, &r.voice).await;
    let on = SelfChange {
        camera: Some(true),
        ..SelfChange::default()
    };
    let error = in_time(bob.update(on)).await.unwrap_err();
    assert!(
        said(&error).starts_with("This call already has as many cameras"),
        "{}",
        said(&error)
    );
    assert!(!bob.me().unwrap().camera);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_channel_that_takes_no_calls_is_refused() {
    let r = room(CallHosting::mesh()).await;
    let text = r.h.provider.create_channel(&r.group, "general");
    let place = channel_uri(&r.h.provider, &r.group, &text);
    let error = in_time(r.social.join_call(&r.ada, &place, JoinOptions::default()))
        .await
        .err()
        .expect("not a call channel");
    assert!(
        said(&error).contains("could not take this"),
        "{}",
        said(&error)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_provider_that_hosts_no_calls_says_so() {
    let h = home().await;
    let (_, group, channel) = h.bob_with_group();
    h.add().await;
    let place = channel_uri(&h.provider, &group, &channel);
    let found = in_time(h.social.call_place(&h.account(), &place))
        .await
        .unwrap();
    assert_eq!(found.calls, None);
    let error = in_time(
        h.social
            .join_call(&h.account(), &place, JoinOptions::default()),
    )
    .await
    .err()
    .expect("no calls here");
    assert!(matches!(error, SocialError::NoCalls { direct: false, .. }));
    assert_eq!(
        said(&error),
        format!("{} doesn't host calls.", h.provider.authority())
    );
}
