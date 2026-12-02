//! Scrolling back around a gap: what is above it is not what is below it,
//! whatever else is here, and nothing is lost between the two.

use postrinch_social::Social;

use super::{Scroll, in_time};
use crate::live::{Told, is_new};
use crate::outbox::{chat, queue, until_sent};
use postrinch_store::Stamp;

#[tokio::test]
async fn a_backfill_out_of_reach_part_way_is_tried_again() {
    let s = Scroll::synced(60).await;
    s.post(120);
    let faults = s.h.provider.faults();
    faults.set_replay_limit(Some(0));
    faults.hide_next_pages_ending(Some("/messages"));
    let (_social, mut told) = s.go_live().await;
    told.caught_up(1).await;
    assert_eq!(s.kept(), s.there(120, 50), "nothing above the gap");
    // An event there moves nothing past what is missing.
    let before = s.stored();
    s.post(1);
    s.until_answered(2, 404).await;
    assert_eq!(s.stored(), before);
    faults.hide_next_pages_ending(None);
    let all = s.h.provider.messages(&s.group, &s.channel);
    let newest = all.last().unwrap().id.to_string();
    told.until("the newest", |e| is_new(e, &newest)).await;
    s.all_older().await;
    assert_eq!(s.kept(), s.there(0, 181));
}

#[tokio::test]
async fn a_place_gone_is_not_asked_for_again_and_again() {
    let s = Scroll::synced(60).await;
    s.post(120);
    let faults = s.h.provider.faults();
    faults.set_replay_limit(Some(0));
    faults.hide_reads_ending(Some("/messages"));
    let before = s.stored();
    let (social, mut told) = s.go_live().await;
    told.caught_up(1).await;
    // The refresh of the connection itself asks once more.
    s.until_answered(2, 404).await;
    let asked = s.asked();
    // An event while it cannot be read, if it comes, moves no cursor.
    s.post(1);
    told.settle(std::time::Duration::from_millis(700)).await;
    assert_eq!(s.asked(), asked, "no try by itself");
    assert_eq!(s.stored().cursors, before.cursors);
    // Back, it is read from where it was, on the next connection.
    faults.hide_reads_ending(None);
    social.go_offline(&s.h.account()).await.unwrap();
    let (_social, mut told) = s.go_live().await;
    told.caught_up(1).await;
    s.all_older().await;
    assert_eq!(s.kept(), s.there(0, 181));
}

/// Back online with a replay too long, then scrolled to the beginning.
async fn backfilled(s: &Scroll) -> (Social, Told) {
    s.h.provider.faults().set_replay_limit(Some(0));
    let (social, mut told) = s.go_live().await;
    told.caught_up(1).await;
    s.all_older().await;
    (social, told)
}

#[tokio::test]
async fn a_post_of_ones_own_above_a_gap_does_not_hide_it() {
    let s = Scroll::synced(60).await;
    s.post(120);
    queue(&s.h, "c1", &s.place, &chat("mine", None));
    // Its answer is kept while the gap is open.
    s.h.social.send_outbox(&s.h.account()).await.unwrap();
    assert_eq!(s.kept().len(), 51);
    let (_social, _told) = backfilled(&s).await;
    assert_eq!(s.kept(), s.there(0, 181));
    assert!(!s.has_older().await);
}

#[tokio::test]
async fn a_post_queued_while_offline_does_not_hide_a_gap() {
    let s = Scroll::synced(60).await;
    s.post(120);
    queue(&s.h, "c1", &s.place, &chat("mine", None));
    let (_social, _told) = backfilled(&s).await;
    until_sent(&s.h).await;
    s.all_older().await;
    assert_eq!(s.kept(), s.there(0, 181));
    assert!(!s.has_older().await);
}

#[tokio::test]
async fn a_sync_above_a_gap_does_not_hide_it() {
    let s = Scroll::synced(60).await;
    s.post(120);
    s.sync().await;
    assert_eq!(s.kept().len(), 100, "a page above the gap");
    let (_social, _told) = backfilled(&s).await;
    assert_eq!(s.kept(), s.there(0, 180));
    assert!(!s.has_older().await);
}

#[tokio::test]
async fn messages_that_came_live_are_what_a_backfill_reads_back_to() {
    let s = Scroll::synced(10).await;
    let (social, mut told) = s.go_live().await;
    told.caught_up(1).await;
    // Enough that the newest page does not reach what was synced.
    s.post(70);
    let last = s.there(0, 1).remove(0);
    told.until("the last", |e| is_new(e, &last)).await;
    social.go_offline(&s.h.account()).await.unwrap();
    s.post(5);
    let asked = s.asked();
    s.h.provider.faults().set_replay_limit(Some(0));
    let (_social, mut told) = s.go_live().await;
    told.caught_up(1).await;
    assert_eq!(s.kept(), s.there(0, 85));
    assert_eq!(s.asked(), asked + 1, "the first page has it");
}

#[tokio::test]
async fn a_walk_for_a_place_joined_again_meanwhile_is_not_kept() {
    let s = Scroll::synced(160).await;
    s.older().await.unwrap();
    // So that the page the walk ends on has messages below the bottom.
    s.post(10);
    s.change_cursors(|c| c.side_mut(false).set_older(None));
    let hold = s.h.provider.faults().hold_answers_ending("/messages");
    let (social, account, place) = (s.h.social.clone(), s.h.account(), s.place.clone());
    let ask = tokio::spawn(async move { in_time(social.fetch_older(&account, &place)).await });
    hold.caught(1).await;
    let mut again = s.stored();
    again.cursors = Default::default();
    let store = s.h.social.store();
    store.remove_social_place(&s.h.account(), &s.place).unwrap();
    store.put_social_place(&again).unwrap();
    drop(hold);
    assert_eq!(ask.await.unwrap().unwrap().kept, 50);
    assert_eq!(s.kept(), s.there(0, 50), "read from the newest");
    s.all_older().await;
    assert_eq!(s.kept(), s.there(0, 170));
}

#[tokio::test]
async fn cursors_of_a_development_build_are_begun_again_from_the_newest() {
    // Format 4 before it kept the run: a cursor, and strays with nothing
    // to tell them by.
    let s = Scroll::synced(160).await;
    queue(&s.h, "c1", &s.place, &chat("mine", None));
    s.post(120);
    s.h.social.send_outbox(&s.h.account()).await.unwrap();
    s.change_cursors(|c| c.side_mut(false).forgotten(Stamp::fresh()));
    let below = s.h.social.older_below(&s.h.account(), &s.place).await;
    assert_eq!(below.unwrap(), Some(i64::MAX), "nothing says where");
    s.h.provider.faults().set_replay_limit(Some(0));
    let (_social, mut told) = s.go_live().await;
    told.caught_up(1).await;
    let cursors = s.stored().cursors;
    assert!(cursors.side(false).run().is_some(), "begun by the backfill");
    s.all_older().await;
    assert_eq!(s.kept(), s.there(0, 281));
    assert!(!s.has_older().await);
}

#[tokio::test]
async fn a_lost_cursor_of_a_development_build_is_begun_again_from_the_newest() {
    let s = Scroll::synced(160).await;
    s.change_cursors(|c| {
        c.side_mut(false).forgotten(Stamp::fresh());
    });
    s.post(70);
    s.all_older().await;
    assert_eq!(s.kept(), s.there(0, 230));
}

#[tokio::test]
async fn where_a_development_build_scrolled_to_is_not_gone_on_from() {
    // Scrolling on from there, or the beginning found before, says nothing
    // of a gap above.
    for complete in [false, true] {
        let s = Scroll::synced(160).await;
        if complete {
            s.all_older().await;
        }
        s.post(120);
        s.change_cursors(|c| c.side_mut(false).forgotten(Stamp::fresh()));
        assert!(s.has_older().await, "complete: {complete}");
        s.all_older().await;
        assert_eq!(s.kept(), s.there(0, 280), "complete: {complete}");
        assert!(!s.has_older().await);
    }
}
