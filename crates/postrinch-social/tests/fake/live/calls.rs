//! A call channel's call, kept live in its record (§9.3): started,
//! joined, left and ended.

use std::time::Duration;

use postrinch_social::LiveEvent;
use serde_json::{Value, json};

use super::live;
use crate::common::{Home, channel_uri, home};

/// Whether `event` says `place` changed.
fn is_place(event: &LiveEvent, place: &str) -> bool {
    matches!(event, LiveEvent::Place { place: told, .. } if told == place)
}

/// The `call` of the place's kept record.
fn call(h: &Home, place: &str) -> Value {
    let kept = h
        .social
        .store()
        .social_place(&h.account(), place)
        .unwrap()
        .expect("the call channel is kept");
    kept.object["call"].clone()
}

/// How many times `place` was told changed.
fn places_told(seen: &[LiveEvent], place: &str) -> usize {
    seen.iter().filter(|e| is_place(e, place)).count()
}

#[tokio::test]
async fn a_call_is_kept_as_it_starts_is_joined_and_left_and_ends() {
    let h = home().await;
    let (bob, group, _) = h.bob_with_group();
    let voice = h.provider.create_call_channel(&group, "voice");
    let place = channel_uri(&h.provider, &group, &voice);
    let (_social, mut told) = live(&h, 1).await;
    assert_eq!(
        call(&h, &place),
        json!({"active": false, "participants": []})
    );
    let (bob_s, ada_s) = (bob.to_string(), h.ada.to_string());

    h.provider.start_call(&bob, &group, &voice);
    told.until("the call starting", |e| is_place(e, &place))
        .await;
    assert_eq!(
        call(&h, &place),
        json!({"active": true, "participants": [bob_s]})
    );

    h.provider.join_call(&h.ada, &group, &voice);
    told.until("Ada joining", |e| is_place(e, &place)).await;
    assert_eq!(
        call(&h, &place),
        json!({"active": true, "participants": [bob_s, ada_s]})
    );

    h.provider.leave_call(&bob, &group, &voice);
    told.until("Bob leaving", |e| is_place(e, &place)).await;
    assert_eq!(
        call(&h, &place),
        json!({"active": true, "participants": [ada_s]})
    );

    h.provider.end_call(&group, &voice);
    told.until("the call ending", |e| is_place(e, &place)).await;
    assert_eq!(
        call(&h, &place),
        json!({"active": false, "participants": []})
    );
}

#[tokio::test]
async fn the_last_to_leave_ends_the_call() {
    let h = home().await;
    let (bob, group, _) = h.bob_with_group();
    let voice = h.provider.create_call_channel(&group, "voice");
    let place = channel_uri(&h.provider, &group, &voice);
    let (_social, mut told) = live(&h, 1).await;

    h.provider.start_call(&bob, &group, &voice);
    told.until("the call starting", |e| is_place(e, &place))
        .await;
    h.provider.leave_call(&bob, &group, &voice);
    // Bob's leaving empties the call, and its end says it is over.
    told.until("Bob leaving", |e| is_place(e, &place)).await;
    told.until("the call ending", |e| is_place(e, &place)).await;
    assert_eq!(
        call(&h, &place),
        json!({"active": false, "participants": []})
    );
}

#[tokio::test]
async fn a_repeated_call_event_is_told_once() {
    let h = home().await;
    let (bob, group, _) = h.bob_with_group();
    let voice = h.provider.create_call_channel(&group, "voice");
    let place = channel_uri(&h.provider, &group, &voice);
    let (_social, mut told) = live(&h, 1).await;
    h.provider.faults().duplicate_events(true);

    h.provider.start_call(&bob, &group, &voice);
    h.provider.join_call(&h.ada, &group, &voice);
    told.until("the call starting", |e| is_place(e, &place))
        .await;
    told.until("Ada joining", |e| is_place(e, &place)).await;
    told.settle(Duration::from_millis(300)).await;
    assert_eq!(places_told(&told.seen, &place), 2);
    assert_eq!(
        call(&h, &place),
        json!({"active": true, "participants": [bob.to_string(), h.ada.to_string()]})
    );
}
