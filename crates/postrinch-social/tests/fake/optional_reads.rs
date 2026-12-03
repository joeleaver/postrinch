//! A home provider that keeps no read markers (§7.7) or notification
//! settings (§10.2), as a provider may (§12): an account there is added
//! and synced without them, and nothing is taken as read but what the
//! person read, or found there when adding the account.

use postrinch_ofscp::ofscp_core::wire::{
    DmMessageCreate, ReadMarkerUpdate, ReadMarkersUpdateRequest,
};
use postrinch_ofscp::ofscp_core::{LocalId, dm_id};
use serde_json::json;

use crate::common::{Home, channel_uri, home, in_time};
use crate::live::{Told, live, options, user};

/// Whether each of a place's messages is unread, oldest first.
fn unread(h: &Home, place: &str) -> Vec<bool> {
    h.messages(place).iter().map(|m| m.unread).collect()
}

/// A private message to Ada.
fn to_ada(h: &Home, client_id: &str, text: &str) -> DmMessageCreate {
    serde_json::from_value(json!({
        "clientMessageId": client_id,
        "to": h.ada.to_string(),
        "content": { "text": text, "mime": "text/plain" },
    }))
    .unwrap()
}

/// Ada reads `scope` up to `message` on her phone.
async fn read_on_phone(h: &Home, scope: &LocalId, message: &LocalId) {
    let request = ReadMarkersUpdateRequest {
        markers: vec![ReadMarkerUpdate {
            scope_id: scope.clone(),
            last_read_message_id: message.clone(),
        }],
    };
    h.phone.update_read_markers(&request).await.unwrap();
}

#[tokio::test]
async fn a_provider_without_the_optional_reads_is_used_without_them() {
    for path in ["/api/me/notification-settings", "/api/me/read-markers"] {
        let h = home().await;
        h.provider.faults().hide_reads_ending(Some(path));
        let (bob, group, channel) = h.bob_with_group();
        h.provider.post_as(&bob, &group, &channel, "first");
        h.add().await;
        h.provider.post_as(&bob, &group, &channel, "second");
        h.social.sync(&h.account()).await.expect(path);
        let place = channel_uri(&h.provider, &group, &channel);
        assert_eq!(h.messages(&place).len(), 2, "{path}");
    }
}

/// What is there when the account is added counts as read; what comes
/// after is unread, and notification settings kept before stay.
#[tokio::test]
async fn what_is_kept_stays_when_the_optional_reads_stop() {
    let h = home().await;
    let (bob, group, channel) = h.bob_with_group();
    let place = channel_uri(&h.provider, &group, &channel);
    h.provider.faults().no_read_markers(true);
    h.provider.post_as(&bob, &group, &channel, "before");
    h.add().await;
    let account = h.account();
    h.provider.post_as(&bob, &group, &channel, "after");
    h.social.sync(&account).await.unwrap();
    assert_eq!(unread(&h, &place), [false, true], "read when first seen");

    h.provider.faults().no_notification_settings(true);
    let settings = |h: &Home| {
        let store = h.social.store();
        store.social_account(&account).unwrap().unwrap().settings
    };
    let before = settings(&h);
    assert!(before.is_some());
    h.social.sync(&account).await.unwrap();
    assert_eq!(settings(&h), before);
}

/// A conversation that begins after the account was added: none of it was
/// read.
#[tokio::test]
async fn a_conversation_seen_after_adding_is_unread() {
    let h = home().await;
    h.provider.faults().no_read_markers(true);
    h.add().await;
    let (carol, carol_client) = user(&h, "carol").await;
    let dm = dm_id(&carol, &h.ada);
    carol_client
        .send_dm(&dm, &to_ada(&h, "c1", "hi"))
        .await
        .unwrap();
    h.social.sync(&h.account()).await.unwrap();
    assert_eq!(unread(&h, dm.as_str()), [true]);
}

/// A conversation kept while empty, and a channel that was empty when the
/// account was added: what comes later was not read, whichever sync reads
/// it.
#[tokio::test]
async fn places_known_to_be_empty_show_what_comes_as_unread() {
    let h = home().await;
    h.provider.faults().no_read_markers(true);
    let (bob, group, channel) = h.bob_with_group();
    let (carol, carol_client) = user(&h, "carol").await;
    h.add().await;
    let account = h.account();
    let dm = h
        .social
        .start_conversation(&account, &carol.to_string())
        .await
        .unwrap();
    assert!(h.messages(&dm).is_empty());

    h.provider.post_as(&bob, &group, &channel, "hello");
    // What the person wrote on another device is never unread.
    h.provider.post_as(&h.ada, &group, &channel, "mine");
    let dm_id = dm_id(&carol, &h.ada);
    carol_client
        .send_dm(&dm_id, &to_ada(&h, "c1", "hi"))
        .await
        .unwrap();
    h.social.sync(&account).await.unwrap();
    let place = channel_uri(&h.provider, &group, &channel);
    assert_eq!(unread(&h, &place), [true, false]);
    assert_eq!(unread(&h, &dm), [true]);
}

/// A message arriving live where home keeps no markers is unread.
#[tokio::test]
async fn a_live_message_is_unread() {
    let h = home().await;
    h.provider.faults().no_read_markers(true);
    let (bob, group, channel) = h.bob_with_group();
    let (_social, mut told) = live(&h, 1).await;
    let posted = h.provider.post_as(&bob, &group, &channel, "live");
    let id = posted.id.to_string();
    told.until("the message", |e| crate::live::is_new(e, &id))
        .await;
    let place = channel_uri(&h.provider, &group, &channel);
    assert_eq!(unread(&h, &place), [true]);
}

/// Markers that stop being offered leave what they said read as it is;
/// what comes then is unread.
#[tokio::test]
async fn read_state_stays_when_markers_stop_being_offered() {
    let h = home().await;
    let (bob, group, channel) = h.bob_with_group();
    let place = channel_uri(&h.provider, &group, &channel);
    let one = h.provider.post_as(&bob, &group, &channel, "one");
    h.provider.post_as(&bob, &group, &channel, "two");
    read_on_phone(&h, &channel, &one.id).await;
    h.add().await;
    assert_eq!(unread(&h, &place), [false, true]);

    h.provider.faults().no_read_markers(true);
    h.provider.post_as(&bob, &group, &channel, "three");
    h.social.sync(&h.account()).await.unwrap();
    assert_eq!(unread(&h, &place), [false, true, true]);
    let kept = h.social.store().social_place(&h.account(), &place);
    assert_eq!(kept.unwrap().unwrap().read_marker, Some(one.id.to_string()));
}

/// What the person reads here, where home keeps no markers, stays read.
#[tokio::test]
async fn reading_here_stays_read() {
    let h = home().await;
    h.provider.faults().no_read_markers(true);
    let (bob, group, channel) = h.bob_with_group();
    let place = channel_uri(&h.provider, &group, &channel);
    h.add().await;
    let account = h.account();
    let one = h.provider.post_as(&bob, &group, &channel, "one");
    h.social.sync(&account).await.unwrap();
    assert_eq!(unread(&h, &place), [true]);

    // As the window marks it read.
    let store = h.social.store();
    let newest = &h.messages(&place)[0];
    store
        .set_social_messages_read(&account, &place, (newest.created, newest.seq))
        .unwrap();
    store
        .change_social_place(&account, &place, |p| {
            p.read_marker = Some(one.id.to_string());
        })
        .unwrap();
    h.provider.post_as(&bob, &group, &channel, "two");
    in_time(h.social.sync(&account)).await.unwrap();
    assert_eq!(unread(&h, &place), [false, true]);
}

/// Whether the read state of `place` is a guess.
fn guessed(h: &Home, place: &str) -> bool {
    let account = h.social.store().social_account(&h.account()).unwrap();
    account.unwrap().read_guessed.contains(place)
}

/// A `404` for the markers when the account was added, that was a fault of
/// the moment: once home gives its markers, they say what is read.
#[tokio::test]
async fn a_guess_is_corrected_once_markers_come() {
    let h = home().await;
    let (bob, group, channel) = h.bob_with_group();
    let place = channel_uri(&h.provider, &group, &channel);
    let one = h.provider.post_as(&bob, &group, &channel, "one");
    h.provider.post_as(&bob, &group, &channel, "two");
    h.provider.faults().no_read_markers(true);
    h.add().await;
    let account = h.account();
    assert_eq!(unread(&h, &place), [false, false], "taken as read");
    assert!(guessed(&h, &place));

    h.provider.faults().no_read_markers(false);
    read_on_phone(&h, &channel, &one.id).await;
    h.social.sync(&account).await.unwrap();
    assert_eq!(unread(&h, &place), [false, true], "as home says");
    assert!(!guessed(&h, &place));
    // And no more: what is read here from now on stays read.
    h.social
        .store()
        .set_social_messages_read(&account, &place, (i64::MAX, i64::MAX))
        .unwrap();
    h.social.sync(&account).await.unwrap();
    assert_eq!(unread(&h, &place), [false, false]);
}

/// A conversation taken as read when the account was added is corrected
/// too, as nothing of it read at home.
#[tokio::test]
async fn a_guessed_conversation_is_corrected() {
    let h = home().await;
    let (carol, carol_client) = user(&h, "carol").await;
    let dm = dm_id(&carol, &h.ada);
    for (id, text) in [("c1", "hi"), ("c2", "there")] {
        carol_client
            .send_dm(&dm, &to_ada(&h, id, text))
            .await
            .unwrap();
    }
    h.provider.faults().no_read_markers(true);
    h.add().await;
    assert_eq!(unread(&h, dm.as_str()), [false, false], "taken as read");
    assert!(guessed(&h, dm.as_str()));

    h.provider.faults().no_read_markers(false);
    h.social.sync(&h.account()).await.unwrap();
    assert_eq!(unread(&h, dm.as_str()), [true, true], "none read at home");
    assert!(!guessed(&h, dm.as_str()));
}

/// Home's marker names a message not kept here yet: the correction reads
/// by it once the newest page is kept, so what it says is read is read.
#[tokio::test]
async fn a_guess_is_corrected_by_a_marker_ahead_of_what_is_kept() {
    let h = home().await;
    let (bob, group, channel) = h.bob_with_group();
    let place = channel_uri(&h.provider, &group, &channel);
    h.provider.post_as(&bob, &group, &channel, "one");
    h.provider.post_as(&bob, &group, &channel, "two");
    h.provider.faults().no_read_markers(true);
    h.add().await;
    let account = h.account();

    h.provider.faults().no_read_markers(false);
    // Later: a message in the marker's own second may be on either side
    // of it, and is unread.
    h.provider.faults().set_clock_offset(10);
    let three = h.provider.post_as(&bob, &group, &channel, "three");
    h.provider.post_as(&bob, &group, &channel, "four");
    read_on_phone(&h, &channel, &three.id).await;
    h.social.sync(&account).await.unwrap();
    assert_eq!(unread(&h, &place), [false, false, false, true]);
    assert!(!guessed(&h, &place));
}

/// The app syncs only places live events cannot resume (`Pages::Unresumable`)
/// after adding an account. A guessed place is still corrected there, even
/// by a marker older than all of its kept page.
#[tokio::test]
async fn a_guess_is_corrected_when_going_live() {
    let h = home().await;
    let (bob, group, channel) = h.bob_with_group();
    let place = channel_uri(&h.provider, &group, &channel);
    // More than a page: the oldest is not kept when the account is added.
    let first = h.provider.post_as(&bob, &group, &channel, "0");
    for n in 1..=50 {
        h.provider.post_as(&bob, &group, &channel, &n.to_string());
    }
    h.provider.faults().no_read_markers(true);
    h.add().await;
    assert!(unread(&h, &place).iter().all(|u| !u), "taken as read");

    h.provider.faults().no_read_markers(false);
    read_on_phone(&h, &channel, &first.id).await;
    let social = h.social.clone().with_live_options(options());
    let mut told = Told::new(&social);
    in_time(social.go_live(&h.account())).await.expect("live");
    told.caught_up(1).await;
    let kept = unread(&h, &place);
    assert_eq!(kept.len(), 50);
    assert!(kept.iter().all(|u| *u), "read only up to the oldest");
    assert!(!guessed(&h, &place));
}
