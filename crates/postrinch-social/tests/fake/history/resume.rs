//! Scrolling back and what is above it: gaps a backfill fills, and where
//! it starts from when its cursor is lost.

use postrinch_ofscp::http::PageRequest;

use super::Scroll;
use crate::live::{Told, is_new, options};

#[tokio::test]
async fn a_gap_is_not_taken_for_older_messages() {
    let s = Scroll::synced(60).await;
    let before = s.stored();
    // Missed, more than a page of them, and nothing has read them yet.
    s.post(120);
    let page = s.older().await.unwrap();
    assert_eq!((page.kept, page.more), (10, false));
    assert_eq!(s.kept(), s.there(120, 60));
    s.assert_no_news(&before, 50);

    s.h.provider.faults().set_replay_limit(Some(0));
    let social = s.h.social.clone().with_live_options(options());
    let mut told = Told::new(&social);
    social.go_live(&s.h.account()).await.unwrap();
    told.caught_up(1).await;
    assert_eq!(s.kept(), s.there(0, 180));
    assert!(!s.has_older().await);
}

#[tokio::test]
async fn a_backfill_that_fails_part_way_leaves_no_gap() {
    let s = Scroll::synced(160).await;
    // The backfill asks for pages of a hundred: three of them reach what
    // was kept, the last going thirty below it.
    s.post(220);
    let faults = s.h.provider.faults();
    faults.set_replay_limit(Some(0));
    faults.fail_next_pages_ending(Some("/messages"));
    let social = s.h.social.clone().with_live_options(options());
    let mut told = Told::new(&social);
    social.go_live(&s.h.account()).await.unwrap();
    s.until_answered(1, 500).await;
    assert_eq!(s.kept(), s.there(220, 50), "nothing above the gap");
    faults.fail_next_pages_ending(None);
    // Tried again by itself, its newest page kept last.
    let all = s.h.provider.messages(&s.group, &s.channel);
    let newest = all.last().unwrap().id.to_string();
    told.until("the newest", |e| is_new(e, &newest)).await;
    assert_eq!(s.kept(), s.there(0, 300));
    s.all_older().await;
    assert_eq!(s.kept(), s.there(0, 380));
}

#[tokio::test]
async fn a_cursor_the_provider_no_longer_takes_is_found_again() {
    let s = Scroll::synced(160).await;
    assert_eq!(s.older().await.unwrap().kept, 50);
    s.change_cursors(|c| c.side_mut(false).set_older(Some("expired")));
    s.all_older().await;
    assert_eq!(s.kept(), s.there(0, 160));
}

#[tokio::test]
async fn a_lost_cursor_is_found_again_below_a_gap() {
    let s = Scroll::synced(160).await;
    s.change_cursors(|c| c.side_mut(false).set_older(None));
    // Above what is kept, and wider than a page.
    s.post(130);
    s.all_older().await;
    assert_eq!(s.kept(), s.there(130, 160), "the gap is not kept");
    assert!(!s.has_older().await);
}

#[tokio::test]
async fn a_gap_of_the_same_second_as_what_is_kept_is_not_kept_either() {
    let s = Scroll::synced_in_one_second(160).await;
    s.change_cursors(|c| c.side_mut(false).set_older(None));
    s.post(130);
    s.all_older().await;
    assert_eq!(s.kept(), s.there(130, 160));
    assert!(!s.has_older().await);
}

#[tokio::test]
async fn a_newest_page_above_a_gap_does_not_say_where_scrolling_starts() {
    let s = Scroll::synced(160).await;
    let before = s.stored();
    s.change_cursors(|c| {
        c.side_mut(false).set_older(None);
        c.side_mut(false).lose_resume();
    });
    s.post(70);
    s.sync().await;
    let cursors = s.stored().cursors;
    let (side, was) = (cursors.side(false), before.cursors.side(false));
    assert_eq!((side.older(), side.resume()), (None, None));
    assert_eq!(side.run(), was.run());
    s.all_older().await;
    let mut expected = s.there(0, 50);
    expected.extend(s.there(70, 160));
    expected.sort();
    assert_eq!(s.kept(), expected, "all but the gap");
    // With no cursor to resume from, the gap is read when it goes live.
    let (_social, mut told) = s.go_live().await;
    told.caught_up(1).await;
    assert_eq!(s.kept(), s.there(0, 230));
    assert!(!s.has_older().await);
}

#[tokio::test]
async fn an_ask_goes_on_past_a_page_that_is_here_already() {
    let s = Scroll::synced(60).await;
    s.post(10);
    s.sync().await;
    assert_eq!(s.kept(), s.there(0, 60));
    let newest =
        s.h.phone
            .messages(&s.group, &s.channel, &PageRequest::newest())
            .await
            .unwrap();
    s.change_cursors(|c| {
        c.side_mut(false)
            .set_older(newest.page.prev_cursor.as_deref())
    });
    let asked = s.asked();
    let page = s.older().await.unwrap();
    assert_eq!((page.kept, page.more), (10, false));
    assert_eq!(s.asked(), asked + 2);
    assert_eq!(s.kept(), s.there(0, 70));
}
