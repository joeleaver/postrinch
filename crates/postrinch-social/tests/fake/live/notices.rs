//! The notification feed (§10.1) as a later provider may fill it: an
//! entry of a type, or with a subject, this version cannot read is kept
//! whole and told, and never costs the page it came in.

use postrinch_ofscp::ofscp_core::wire::{NotificationKind, NotificationSubject};
use postrinch_social::LiveEvent;
use serde_json::{Map, Value, json};

use super::live;
use crate::common::home;

fn fields(value: Value) -> Map<String, Value> {
    let Value::Object(map) = value else {
        unreachable!("an object")
    };
    map
}

#[tokio::test]
async fn an_entry_this_version_cannot_read_is_kept_whole_beside_the_rest() {
    let h = home().await;
    let (bob, group, general) = h.bob_with_group();
    let posted = h.provider.post_as(&bob, &group, &general, "a message");
    let mention = h.provider.notify(
        &h.ada,
        &bob,
        NotificationKind::Mention,
        NotificationSubject::Message {
            source_message_id: posted.id.clone(),
            channel_id: general.clone(),
            group_id: group.clone(),
        },
    );
    // A kind this version does not know, about something it cannot read.
    let poll = h.provider.notify(
        &h.ada,
        &bob,
        NotificationKind::from("pollClosed"),
        NotificationSubject::Other(fields(json!({"pollId": "poll_1"}))),
    );
    // A known kind whose fields do not fit its subject.
    let odd = h.provider.notify(
        &h.ada,
        &bob,
        NotificationKind::Reply,
        NotificationSubject::Other(fields(json!({"threadId": "thr_1"}))),
    );

    let (social, mut told) = live(&h, 1).await;
    let is_told = |e: &LiveEvent, id: &str| match e {
        LiveEvent::Notification { id: told, .. } => told == id,
        _ => false,
    };
    // The catch-up may have told some already, while going live.
    for id in [&mention, &poll, &odd] {
        if !told.seen.iter().any(|e| is_told(e, id.as_str())) {
            told.until("each entry", |e| is_told(e, id.as_str())).await;
        }
    }

    let kept = social
        .store()
        .social_notifications(&h.account(), 10)
        .unwrap();
    let whole = |id: &str| {
        &kept
            .iter()
            .find(|n| n.id == id)
            .unwrap_or_else(|| panic!("{id} kept: {kept:?}"))
            .notification
    };
    assert_eq!(
        whole(mention.as_str())["sourceMessageId"],
        posted.id.as_str()
    );
    let poll = whole(poll.as_str());
    assert_eq!(poll["type"], "pollClosed");
    assert_eq!(poll["pollId"], "poll_1");
    let odd = whole(odd.as_str());
    assert_eq!(odd["type"], "reply");
    assert_eq!(odd["threadId"], "thr_1");
}
