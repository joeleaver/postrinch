//! Pages asked for one after the other.

use postrinch_social::{LiveEvent, SocialError};
use serde_json::json;

use super::Scroll;
use crate::live::Told;
use crate::outbox::{chat, outbox, queue};

#[tokio::test]
async fn pages_are_fetched_back_to_the_beginning_and_then_no_more() {
    let s = Scroll::synced(130).await;
    let before = s.stored();
    assert!(before.cursors.side(false).resume().is_some() && before.last_activity.is_some());
    assert_eq!(s.kept(), s.there(0, 50));
    let mut told = Told::new(&s.h.social);

    assert!(s.has_older().await);
    let (account, place) = (s.h.account(), s.place.as_str());
    let oldest = |s: &Scroll| s.h.messages(place).iter().map(|m| m.created).min();
    let below = s.h.social.older_below(&account, place).await.unwrap();
    assert_eq!(below, oldest(&s));
    let page = s.older().await.unwrap();
    assert_eq!((page.kept, page.shown, page.more), (50, 50, true));
    let below = s.h.social.older_below(&account, place).await.unwrap();
    assert_eq!(below, oldest(&s));
    assert_eq!(s.kept(), s.there(0, 100), "the next fifty, and no gap");
    s.assert_no_news(&before, 50);
    let event = told.until("the page", |_| true).await;
    assert_eq!(
        event,
        LiveEvent::Older {
            account: s.h.account(),
            place: s.place.clone(),
            page,
        }
    );
    let newest = page.newest.expect("some were kept");
    assert!(s.h.messages(&s.place).iter().any(|m| m.created == newest));

    let page = s.older().await.unwrap();
    assert_eq!((page.kept, page.more), (30, false));
    assert_eq!(s.kept(), s.there(0, 130));
    s.assert_no_news(&before, 50);
    told.until(
        "the last page",
        |e| matches!(e, LiveEvent::Older { page, .. } if !page.more),
    )
    .await;
    assert_eq!(told.seen.len(), 2, "nothing else: {:?}", told.seen);

    let asked = s.asked();
    assert!(!s.has_older().await);
    let page = s.older().await.unwrap();
    assert_eq!((page.kept, page.newest, page.more), (0, None, false));
    // Nor after a restart, nor a sync.
    s.sync().await;
    let restarted = s.h.social_with_keys(s.h.keys.clone());
    assert!(!restarted.has_older(&account, place).await.unwrap());
    let page = restarted.fetch_older(&account, place).await.unwrap();
    assert!(!page.more);
    assert_eq!(s.asked(), asked + 1, "only the sync's newest page");
}

#[tokio::test]
async fn a_history_of_one_page_asks_nothing() {
    let s = Scroll::synced(50).await;
    let asked = s.asked();
    assert!(!s.has_older().await);
    assert!(!s.older().await.unwrap().more);
    assert_eq!(s.asked(), asked);
}

#[tokio::test]
async fn messages_of_one_second_are_not_lost_where_a_page_cuts_through_them() {
    // The fake cuts pages by its own order.
    let s = Scroll::synced_in_one_second(160).await;
    s.all_older().await;
    assert_eq!(s.kept(), s.there(0, 160));
}

#[tokio::test]
async fn an_old_mention_is_marked_but_is_no_news() {
    let s = Scroll::new(0).await;
    let text = format!("over to you @{}", s.h.ada);
    let old = s.h.provider.post_as(&s.bob, &s.group, &s.channel, &text);
    s.post(50);
    s.h.add().await;
    s.sync().await;
    let before = s.stored();
    s.older().await.unwrap();
    let kept = s.h.messages(&s.place);
    let old = kept.iter().find(|m| m.id == old.id.to_string()).unwrap();
    assert!(old.mentions_me && !old.unread);
    s.assert_no_news(&before, 50);
}

#[tokio::test]
async fn a_failed_page_changes_nothing_and_is_asked_for_again() {
    let s = Scroll::synced(60).await;
    let before = s.stored();
    let faults = s.h.provider.faults();
    faults.fail_next_pages_ending(Some("/messages"));
    let mut told = Told::new(&s.h.social);
    for _ in 0..2 {
        let error = s.older().await.unwrap_err();
        assert!(error.worth_retrying(), "{error}");
        assert_eq!(s.stored(), before);
        assert_eq!(s.kept(), s.there(0, 50));
    }
    faults.fail_next_pages_ending(None);
    let page = s.older().await.unwrap();
    assert_eq!((page.kept, page.more), (10, false));
    let first = told.until("an event", |_| true).await;
    assert!(
        matches!(first, LiveEvent::Older { .. }),
        "nothing was told of the failures: {first:?}"
    );
}

#[tokio::test]
async fn what_cannot_be_asked_again_says_so() {
    let s = Scroll::synced(60).await;
    let (social, me) = (&s.h.social, s.h.account());
    let nowhere = social
        .fetch_older(&me, "https://a.example/api/groups/g/channels/c")
        .await
        .unwrap_err();
    assert!(matches!(nowhere, SocialError::NoPlace { .. }), "{nowhere}");
    let no_one = social
        .fetch_older("nobody@a.example", &s.place)
        .await
        .unwrap_err();
    assert!(matches!(no_one, SocialError::NoAccount(_)), "{no_one}");
    s.h.provider.remove_group(&s.group);
    let gone = s.older().await.unwrap_err();
    for error in [nowhere, no_one, gone] {
        assert!(!error.worth_retrying(), "{error}");
    }
}

#[tokio::test]
async fn a_place_left_and_joined_again_is_read_from_the_newest_again() {
    let s = Scroll::synced(60).await;
    assert!(!s.older().await.unwrap().more);
    s.h.social
        .store()
        .remove_social_place(&s.h.account(), &s.place)
        .unwrap();
    s.post(10);
    s.sync().await;
    assert_eq!(s.kept(), s.there(0, 50));
    assert!(s.has_older().await);
    let page = s.older().await.unwrap();
    assert_eq!((page.kept, page.more), (20, false));
    assert_eq!(s.kept(), s.there(0, 70));
}

#[tokio::test]
async fn a_place_whose_messages_were_cleared_is_read_from_the_newest_again() {
    let s = Scroll::synced(60).await;
    assert!(!s.older().await.unwrap().more);
    let live = s.stored().cursors.side(false).resume().map(str::to_owned);
    for id in s.kept() {
        s.h.social
            .store()
            .remove_social_message(&s.h.account(), &s.place, &id)
            .unwrap();
    }
    assert!(s.has_older().await);
    assert_eq!(s.older().await.unwrap().kept, 50);
    assert_eq!(s.kept(), s.there(0, 50));
    assert_eq!(
        s.stored().cursors.side(false).resume(),
        live.as_deref(),
        "events resume as before"
    );
    assert!(!s.older().await.unwrap().more);
    assert_eq!(s.kept(), s.there(0, 60));
}

#[tokio::test]
async fn a_page_of_replies_is_kept_for_their_thread() {
    let s = Scroll::new(0).await;
    let bob = s.bob_client().await;
    let text = |text: &str| json!({ "text": text, "mime": "text/plain" });
    let parent = s
        .post_body(&bob, json!({ "content": text("which?") }))
        .await;
    for i in 0..60 {
        let reply = json!({
            "content": text(&format!("reply {i}")),
            "reference": { "type": "reply", "id": parent.id },
        });
        s.post_body(&bob, reply).await;
    }
    s.post(50);
    s.h.add().await;
    s.sync().await;
    // What they answer is older still: they are listed, by themselves.
    let page = s.older().await.unwrap();
    assert_eq!((page.kept, page.shown, page.more), (50, 50, true));
    // The rest come with what they answer, which alone is listed.
    let page = s.older().await.unwrap();
    assert_eq!((page.kept, page.shown, page.more), (11, 1, false));
    let replies =
        s.h.social
            .store()
            .social_replies(&s.h.account(), &s.place, parent.id.as_str())
            .unwrap();
    assert_eq!(replies.len(), 60, "the thread is whole");
}

#[tokio::test]
async fn a_queued_post_found_on_an_older_page_is_settled() {
    let s = Scroll::new(0).await;
    // Sent before from here, its answer never having arrived.
    let body = json!({
        "clientMessageId": "c1",
        "content": { "text": "mine", "mime": "text/plain" },
    });
    s.post_body(&s.h.phone, body).await;
    s.post(50);
    s.h.add().await;
    s.sync().await;
    queue(&s.h, "c1", &s.place, &chat("mine", None));
    let mut told = Told::new(&s.h.social);
    assert_eq!(s.older().await.unwrap().kept, 1);
    assert!(outbox(&s.h).is_empty());
    told.until(
        "the post sent",
        |e| matches!(e, LiveEvent::Sent { client_id, .. } if client_id == "c1"),
    )
    .await;
}
