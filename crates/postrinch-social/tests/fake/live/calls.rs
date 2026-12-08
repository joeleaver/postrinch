//! A call channel's call, kept live in its record (§9.3): started,
//! joined, left and ended.

use std::time::Duration;

use postrinch_ofscp::ofscp_core::ObjectUri;
use postrinch_ofscp::ofscp_core::wire::GroupPointerRequest;
use postrinch_ofscp_fake::FakeProvider;
use postrinch_social::LiveEvent;
use serde_json::{Value, json};

use super::dms::caught_up_at;
use super::{Told, is_new, live};
use crate::common::{Home, PASSWORD, channel_uri, group_uri, home, in_time};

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

/// The record's `call` of a channel with no call going.
fn quiet() -> Value {
    json!({"state": "inactive"})
}

/// A participant as a call summary keeps one, sending nothing.
fn p(user: &str) -> Value {
    json!({"user": user, "muted": false, "deafened": false, "camera": false,
           "screen": false})
}

/// Which call is going in `place`, and when it began, as its record
/// keeps them.
struct Begun {
    id: Value,
    at: Value,
}

fn begun(h: &Home, place: &str) -> Begun {
    let kept = call(h, place);
    assert!(kept["id"].is_string(), "a call going is named: {kept}");
    assert!(kept["startedAt"].is_string(), "and says when: {kept}");
    Begun {
        id: kept["id"].clone(),
        at: kept["startedAt"].clone(),
    }
}

/// The record's `call` of call `begun`, begun by `by`, with `users` in it.
fn going(begun: &Begun, by: &str, users: &[&str]) -> Value {
    let users: Vec<Value> = users.iter().map(|u| p(u)).collect();
    json!({"state": "active", "id": begun.id, "startedAt": begun.at,
           "startedBy": by, "participants": users})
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
    assert_eq!(call(&h, &place), quiet());
    let (bob_s, ada_s) = (bob.to_string(), h.ada.to_string());

    h.provider.start_call(&bob, &group, &voice);
    told.until("the call starting", |e| is_place(e, &place))
        .await;
    let begun = begun(&h, &place);
    assert_eq!(call(&h, &place), going(&begun, &bob_s, &[&bob_s]));

    h.provider.join_call(&h.ada, &group, &voice);
    told.until("Ada joining", |e| is_place(e, &place)).await;
    assert_eq!(call(&h, &place), going(&begun, &bob_s, &[&bob_s, &ada_s]));

    h.provider.leave_call(&bob, &group, &voice);
    told.until("Bob leaving", |e| is_place(e, &place)).await;
    assert_eq!(call(&h, &place), going(&begun, &bob_s, &[&ada_s]));

    h.provider.end_call(&group, &voice);
    told.until("the call ending", |e| is_place(e, &place)).await;
    assert_eq!(call(&h, &place), quiet());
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
    assert_eq!(call(&h, &place), quiet());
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
        going(
            &begun(&h, &place),
            &bob.to_string(),
            &[&bob.to_string(), &h.ada.to_string()]
        )
    );
}

/// Wait for `place` to be told changed, unless it was told since `from`.
async fn place_told_since(told: &mut Told, from: usize, what: &str, place: &str) {
    if !told.seen[from..].iter().any(|e| is_place(e, place)) {
        told.until(what, |e| is_place(e, place)).await;
    }
}

#[tokio::test]
async fn a_call_starting_while_a_sync_runs_is_not_written_over() {
    let h = home().await;
    let (bob, group, _) = h.bob_with_group();
    let voice = h.provider.create_call_channel(&group, "voice");
    let place = channel_uri(&h.provider, &group, &voice);
    let (social, mut told) = live(&h, 1).await;

    // A sync reads the group's channels while no call is going, and its
    // answer is held back while the call starts.
    let hold = h.provider.faults().hold_answers_ending("/channels");
    let sync = tokio::spawn({
        let (social, account) = (social.clone(), h.account());
        async move { social.sync(&account).await }
    });
    hold.caught(1).await;
    let from = told.seen.len();
    h.provider.start_call(&bob, &group, &voice);
    // Long enough for the event to be kept, were it not to wait for the
    // sync: the sync would then write the channel as it read it over it.
    told.settle(Duration::from_millis(500)).await;
    drop(hold);
    sync.await.unwrap().expect("the sync");
    place_told_since(&mut told, from, "the call starting", &place).await;
    assert_eq!(
        call(&h, &place),
        going(&begun(&h, &place), &bob.to_string(), &[&bob.to_string()])
    );
}

#[tokio::test]
async fn a_call_event_for_a_channel_not_kept_here_keeps_nothing() {
    let h = home().await;
    let (bob, group, general) = h.bob_with_group();
    let voice = h.provider.create_call_channel(&group, "voice");
    let place = channel_uri(&h.provider, &group, &voice);
    let (_social, mut told) = live(&h, 1).await;
    // Still subscribed, but no longer kept.
    h.social
        .store()
        .remove_social_place(&h.account(), &place)
        .unwrap();

    h.provider.start_call(&bob, &group, &voice);
    // Events come in order: once this one is kept, the call's was read.
    let after = h.provider.post_as(&bob, &group, &general, "after").id;
    let after = after.to_string();
    told.until("the message after", |e| is_new(e, &after)).await;
    assert_eq!(places_told(&told.seen, &place), 0);
    assert!(
        h.social
            .store()
            .social_place(&h.account(), &place)
            .unwrap()
            .is_none(),
        "the channel is not kept again"
    );
}

#[tokio::test]
async fn a_call_ended_while_another_providers_socket_was_down_is_read_again() {
    let h = home().await;
    let away = FakeProvider::start().await.unwrap();
    let dan = away.add_user("dan", PASSWORD);
    let group = away.create_group(&dan, "Away");
    let voice = away.create_call_channel(&group, "voice");
    away.add_member(&group, &h.ada, "member");
    let uri = ObjectUri::canonicalize(&group_uri(&away, &group)).unwrap();
    h.phone
        .put_group_pointer(&uri, &GroupPointerRequest { role: None })
        .await
        .expect("the pointer");
    let place = channel_uri(&away, &group, &voice);
    let (_social, mut told) = live(&h, 2).await;
    away.start_call(&dan, &group, &voice);
    told.until("the call starting", |e| is_place(e, &place))
        .await;

    away.faults().refuse_ws_auth(true);
    away.faults().drop_sockets();
    let authority = away.authority().to_string();
    told.until("the session at Dan's ending", |e| {
        matches!(e, LiveEvent::Disconnected { provider, retry_in: Some(_), .. } if *provider == authority)
    })
    .await;
    // Ended while no socket is there to be told.
    away.end_call(&group, &voice);
    let from = told.seen.len();
    away.faults().refuse_ws_auth(false);
    told.until("catching up at Dan's", |e| caught_up_at(e, &away))
        .await;
    assert!(
        told.seen[from..].iter().any(|e| is_place(e, &place)),
        "the call is told changed"
    );
    assert_eq!(call(&h, &place), quiet());
}

#[tokio::test]
async fn a_sync_while_a_call_is_going_keeps_who_began_it() {
    let h = home().await;
    let (bob, group, _) = h.bob_with_group();
    let voice = h.provider.create_call_channel(&group, "voice");
    let place = channel_uri(&h.provider, &group, &voice);
    let (social, mut told) = live(&h, 1).await;
    h.provider.start_call(&bob, &group, &voice);
    told.until("the call starting", |e| is_place(e, &place))
        .await;
    let begun = begun(&h, &place);
    h.provider.join_call(&h.ada, &group, &voice);
    told.until("Ada joining", |e| is_place(e, &place)).await;

    // The channel read again says who is in the call, but not who began it.
    in_time(social.sync(&h.account())).await.expect("syncs");
    let (bob_s, ada_s) = (bob.to_string(), h.ada.to_string());
    assert_eq!(call(&h, &place), going(&begun, &bob_s, &[&bob_s, &ada_s]));
}
