//! What the fake holds a request's target to: a conforming one when signed
//! (§4.4.2 *Targets*), each parameter an endpoint defines at most once
//! (§2.5), and no reaction `key` of `.` or `..` added (§7.1).

use crate::common::{Ws, anonymous, user};
use ofscp_core::wire::Tier;
use ofscp_core::ws::{Command, Event, ReactionAdd};
use postrinch_ofscp_fake::FakeProvider;
use reqwest::{Method, StatusCode};

#[tokio::test]
async fn a_signed_target_with_a_bare_caret_is_refused() {
    let p = FakeProvider::start().await.unwrap();
    let alice = user(&p, "alice");
    let group = p.create_group(&alice.actor, "Team");
    let channel = p.create_channel(&group, "general");
    let posted = p.post_as(&alice.actor, &group, &channel, "hello");
    let reactions = format!(
        "/api/groups/{}/channels/{}/messages/{}/reactions",
        group.as_str(),
        channel.as_str(),
        posted.id.as_str()
    );
    // reqwest's URL parser leaves `^` in a path, so this is sent, and
    // signed, as is; the current URL Standard would encode it.
    let bare = format!("{reactions}/a^b");
    let r = alice.send(&p, Method::PUT, &bare, None).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST, "{}", r.json);
    let encoded = format!("{reactions}/a%5Eb");
    let r = alice.send(&p, Method::PUT, &encoded, None).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.json);
    assert_eq!(r.json["key"], "a^b");
}

#[tokio::test]
async fn a_defined_parameter_given_twice_is_refused_signed_or_not() {
    let p = FakeProvider::start().await.unwrap();
    let alice = user(&p, "alice");
    let group = p.create_group(&alice.actor, "Open");
    p.configure_group(&group, |g| g.tier = Tier::Public);
    let channel = p.create_channel(&group, "general");
    let base = format!(
        "/api/groups/{}/channels/{}/messages",
        group.as_str(),
        channel.as_str()
    );
    for query in ["limit=1&limit=2", "limit=1&%6Cimit=2", "cursor=a&cursor"] {
        let target = format!("{base}?{query}");
        let r = anonymous(&p, Method::GET, &target, None).await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST, "{query}: {}", r.json);
        let r = alice.send(&p, Method::GET, &target, None).await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST, "{query}: {}", r.json);
    }
    // One the endpoint does not define may repeat.
    let r = alice
        .send(&p, Method::GET, &format!("{base}?x=1&x=2&limit=1"), None)
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.json);
}

#[tokio::test]
async fn a_dot_reaction_key_is_not_added_over_the_websocket() {
    let p = FakeProvider::start().await.unwrap();
    let alice = user(&p, "alice");
    let group = p.create_group(&alice.actor, "Team");
    let channel = p.create_channel(&group, "general");
    let posted = p.post_as(&alice.actor, &group, &channel, "hello");
    let mut ws = Ws::signed_in(&p, &alice).await;
    for key in [".", ".."] {
        ws.send(Command::ReactionAdd(ReactionAdd {
            group_id: group.clone(),
            channel_id: channel.clone(),
            message_id: posted.id.clone(),
            key: key.to_owned(),
            unicode: None,
            image: None,
        }))
        .await;
        match ws.event().await.body {
            Event::Error(e) => assert_eq!(e.status, 400, "{key:?}"),
            other => panic!("{key:?}: expected an error, got {other:?}"),
        }
    }
}
