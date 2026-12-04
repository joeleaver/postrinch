//! Places whose record here does not read: a sync leaves them, with their
//! messages, while they are listed; leaving or unfollowing takes them as
//! it takes one that reads; and starting the conversation again, or a
//! message coming to it, repairs it from what the provider gives.

use std::time::Duration;

use postrinch_ofscp::http::Client;
use postrinch_ofscp::ofscp_core::wire::{DmMessageCreate, FollowCreateRequest, Tier};
use postrinch_ofscp::ofscp_core::{Actor, DmId, LocalId, ObjectRef, dm_id};
use postrinch_store::{KeptPlace, PlaceKind};
use serde_json::json;

use crate::common::{Home, channel_uri, group_uri, home, requests_to};
use crate::live::{is_new, live, user};

fn to(actor: &Actor, client_id: &str, text: &str) -> DmMessageCreate {
    serde_json::from_value(json!({
        "clientMessageId": client_id,
        "to": actor.to_string(),
        "content": { "text": text, "mime": "text/plain" },
    }))
    .unwrap()
}

fn spoil(h: &Home, place: &str) {
    h.social.store().spoil_social_place(&h.account(), place);
}

fn kept(h: &Home, place: &str) -> Option<KeptPlace> {
    h.social
        .store()
        .social_kept_place(&h.account(), place)
        .unwrap()
}

fn reads(h: &Home, place: &str) -> bool {
    matches!(kept(h, place), Some(KeptPlace::Reads(_)))
}

async fn sync(h: &Home) -> postrinch_social::Synced {
    h.social.sync(&h.account()).await.expect("syncs")
}

/// Ada in Bob's group, synced with a message in its channel, the
/// channel's record spoilt. A sync leaves it as it is.
async fn spoilt_channel(h: &Home) -> (LocalId, String) {
    let (bob, group, channel) = h.bob_with_group();
    h.provider.post_as(&bob, &group, &channel, "hello");
    h.add().await;
    let place = channel_uri(&h.provider, &group, &channel);
    spoil(h, &place);
    let synced = sync(h).await;
    assert_eq!((synced.places, synced.skipped), (0, 1));
    assert!(matches!(kept(h, &place), Some(KeptPlace::Unreadable(_))));
    assert_eq!(h.messages(&place).len(), 1, "its messages stay");
    (group, place)
}

/// A public channel of Carol's that Ada follows without joining, synced
/// with a message, its record spoilt.
async fn spoilt_followed(h: &Home) -> (LocalId, ObjectRef, String) {
    let (carol, _) = user(h, "carol").await;
    let group = h.provider.create_group(&carol, "Public");
    h.provider
        .configure_group(&group, |g| g.tier = Tier::Public);
    let channel = h.provider.create_channel(&group, "news");
    h.provider
        .configure_channel(&channel, |c| c.tier = Tier::Public);
    h.provider.post_as(&carol, &group, &channel, "news!");
    let followed = ObjectRef::Local(channel.clone());
    h.phone
        .follow(&FollowCreateRequest {
            channel: followed.clone(),
            group_id: Some(ObjectRef::Local(group.clone())),
        })
        .await
        .unwrap();
    h.add().await;
    let place = channel_uri(&h.provider, &group, &channel);
    spoil(h, &place);
    assert_eq!(sync(h).await.skipped, 1);
    assert_eq!(h.messages(&place).len(), 1);
    (group, followed, place)
}

#[tokio::test]
async fn leaving_takes_a_channel_that_does_not_read_and_joining_again_repairs_it() {
    let h = home().await;
    let (group, place) = spoilt_channel(&h).await;

    h.phone.leave(&group).await.expect("left");
    sync(&h).await;
    assert_eq!(kept(&h, &place), None);
    assert!(h.messages(&place).is_empty());

    h.provider.add_member(&group, &h.ada, "member");
    let synced = sync(&h).await;
    assert_eq!((synced.places, synced.skipped), (1, 0));
    assert!(reads(&h, &place));
    assert_eq!(h.messages(&place).len(), 1);
}

#[tokio::test]
async fn unfollowing_takes_a_channel_that_does_not_read() {
    let h = home().await;
    let (_, followed, place) = spoilt_followed(&h).await;
    h.phone.unfollow(&followed).await.expect("unfollowed");
    sync(&h).await;
    assert_eq!(kept(&h, &place), None);
    assert!(h.messages(&place).is_empty());
}

#[tokio::test]
async fn a_followed_channel_that_does_not_read_outlives_leaving_its_group() {
    let h = home().await;
    let (bob, group, channel) = h.bob_with_group();
    h.provider
        .configure_group(&group, |g| g.tier = Tier::Public);
    h.provider
        .configure_channel(&channel, |c| c.tier = Tier::Public);
    h.provider.post_as(&bob, &group, &channel, "hello");
    let followed = ObjectRef::Local(channel.clone());
    h.phone
        .follow(&FollowCreateRequest {
            channel: followed.clone(),
            group_id: Some(ObjectRef::Local(group.clone())),
        })
        .await
        .unwrap();
    h.add().await;
    let place = channel_uri(&h.provider, &group, &channel);
    spoil(&h, &place);

    h.phone.leave(&group).await.expect("left");
    sync(&h).await;
    let Some(KeptPlace::Unreadable(left)) = kept(&h, &place) else {
        panic!("still followed, and still not reading");
    };
    assert!(left.followed);
    assert_eq!(h.messages(&place).len(), 1);

    h.phone.unfollow(&followed).await.expect("unfollowed");
    sync(&h).await;
    assert_eq!(kept(&h, &place), None);
    assert!(h.messages(&place).is_empty());
}

/// Bob's public group with Ada in it, its channel followed too, synced
/// with a message, the channel's record spoilt.
async fn spoilt_followed_in_group(h: &Home) -> (LocalId, ObjectRef, String) {
    let (bob, group, channel) = h.bob_with_group();
    h.provider
        .configure_group(&group, |g| g.tier = Tier::Public);
    h.provider
        .configure_channel(&channel, |c| c.tier = Tier::Public);
    h.provider.post_as(&bob, &group, &channel, "hello");
    let followed = ObjectRef::Local(channel.clone());
    h.phone
        .follow(&FollowCreateRequest {
            channel: followed.clone(),
            group_id: Some(ObjectRef::Local(group.clone())),
        })
        .await
        .unwrap();
    h.add().await;
    let place = channel_uri(&h.provider, &group, &channel);
    spoil(h, &place);
    (group, followed, place)
}

#[tokio::test]
async fn a_channel_that_does_not_read_in_a_group_and_followed_is_left_once() {
    let h = home().await;
    let (_, _, place) = spoilt_followed_in_group(&h).await;
    let path = place.split_once("://").unwrap().1;
    let path = &path[path.find('/').unwrap()..];
    let read = requests_to(&h.provider, path).len();
    let synced = sync(&h).await;
    assert_eq!((synced.places, synced.skipped), (0, 1));
    assert_eq!(
        requests_to(&h.provider, path).len(),
        read,
        "not read again as a channel followed outside the group"
    );
}

/// Leaving the group of a channel followed keeps the channel apart from
/// it, and a sync then keeps it under its group again, as the provider
/// gives it, whether or not its record reads.
#[tokio::test]
async fn a_followed_channel_that_does_not_read_gets_its_group_back() {
    let h = home().await;
    let (group, _, place) = spoilt_followed_in_group(&h).await;
    h.phone.leave(&group).await.expect("left");
    sync(&h).await;
    let Some(KeptPlace::Unreadable(left)) = kept(&h, &place) else {
        panic!("still followed, and still not reading");
    };
    assert_eq!(left.group, Some(group_uri(&h.provider, &group)));
}

/// Carol, on Ada's provider, who wrote to Ada, and their conversation.
/// What she writes next is in a second of its own: read markers go by
/// time, in whole seconds.
async fn carol_wrote(h: &Home) -> (Actor, Client, DmId) {
    let (carol, client) = user(h, "carol").await;
    let dm = dm_id(&carol, &h.ada);
    let sent = client
        .send_dm(&dm, &to(&h.ada, "c1", "psst"))
        .await
        .unwrap();
    while h.provider.now().as_second() == sent.message().created_at.as_second() {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    (carol, client, dm)
}

#[tokio::test]
async fn starting_a_conversation_that_does_not_read_repairs_it() {
    let h = home().await;
    let (carol, _, dm) = carol_wrote(&h).await;
    h.add().await;
    let place = dm.to_string();
    spoil(&h, &place);
    assert_eq!(sync(&h).await.skipped, 1);

    let started = h
        .social
        .start_conversation(&h.account(), &carol.to_string())
        .await
        .expect("started again");
    assert_eq!(started, place);
    let Some(KeptPlace::Reads(repaired)) = kept(&h, &place) else {
        panic!("repaired");
    };
    assert_eq!(repaired.kind, PlaceKind::Conversation);
    let messages = h.messages(&place);
    assert_eq!(messages.len(), 1);
    assert!(messages[0].unread, "still unread");
    assert_eq!(sync(&h).await.skipped, 0);
}

#[tokio::test]
async fn a_message_to_a_conversation_that_does_not_read_repairs_it() {
    let h = home().await;
    let (_, carol, dm) = carol_wrote(&h).await;
    let place = dm.to_string();
    let (_social, mut told) = live(&h, 1).await;
    spoil(&h, &place);

    let sent = carol
        .send_dm(&dm, &to(&h.ada, "c2", "again"))
        .await
        .unwrap();
    let id = sent.message().id.to_string();
    told.until("the message is kept", |e| is_new(e, &id)).await;
    assert!(reads(&h, &place));
    let messages = h.messages(&place);
    assert_eq!(messages.len(), 2);
    assert!(messages.iter().all(|m| m.unread), "nothing taken as read");

    // Once repaired, a message is kept without reading the list again.
    let path = "/api/me/dms";
    let listed = requests_to(&h.provider, path).len();
    let sent = carol.send_dm(&dm, &to(&h.ada, "c3", "and")).await.unwrap();
    let id = sent.message().id.to_string();
    told.until("the next message is kept", |e| is_new(e, &id))
        .await;
    assert_eq!(requests_to(&h.provider, path).len(), listed);
}
