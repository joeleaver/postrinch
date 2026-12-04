//! A provider whose pages never end: a cursor that comes back, or pages
//! that go on for ever, are no end of a place's history. A walk through
//! them fails, and keeps nothing, rather than going on for ever or taking
//! where it stopped for the beginning.

use postrinch_ofscp::http::{Direction, PageRequest};
use postrinch_social::{LiveOptions, SocialError};
use postrinch_store::SocialPlace;

use super::{Scroll, in_time};
use crate::common::{home, requests_to};
use crate::live::dms::{away, to};
use crate::live::{Told, is_new, options};

/// The cursors the fault goes round: back at once, round a few, never.
const ENDLESS: [usize; 3] = [1, 3, usize::MAX];

/// The provider's pages back to normal, the newest message is waited for:
/// the backfill that failed was tried again.
async fn until_backfilled(s: &Scroll, told: &mut Told) {
    s.h.provider.faults().endless_pages(None);
    let all = s.h.provider.messages(&s.group, &s.channel);
    let newest = all.last().expect("messages").id.to_string();
    told.until("the newest", |e| is_new(e, &newest)).await;
}

#[tokio::test]
async fn a_backfill_through_pages_without_end_keeps_nothing_and_is_tried_again() {
    for cursors in ENDLESS {
        let s = Scroll::synced(60).await;
        s.post(120);
        let faults = s.h.provider.faults();
        faults.set_replay_limit(Some(0));
        faults.endless_pages(Some(cursors));
        // Few pages at most, for pages that never come back round.
        let few = LiveOptions {
            walk_pages: 5,
            ..options()
        };
        let social = s.h.social.clone().with_live_options(few);
        let mut told = Told::new(&social);
        in_time(social.go_live(&s.h.account())).await.expect("live");
        told.caught_up(1).await;
        assert_eq!(
            s.kept(),
            s.there(120, 50),
            "{cursors}: nothing above the gap"
        );
        assert!(s.has_older().await, "{cursors}: the beginning is not here");
        until_backfilled(&s, &mut told).await;
        s.all_older().await;
        assert_eq!(s.kept(), s.there(0, 180), "{cursors}");
        in_time(social.go_offline(&s.h.account())).await.unwrap();
    }
}

#[tokio::test]
async fn a_backfill_counts_its_most_pages_in_pages_of_a_hundred() {
    // Two pages of a hundred reach what is kept; at the provider's default
    // page of fifty, it would take four.
    let s = Scroll::synced(60).await;
    s.post(150);
    s.h.provider.faults().set_replay_limit(Some(0));
    let one = LiveOptions {
        walk_pages: 1,
        ..options()
    };
    let social = s.h.social.clone().with_live_options(one);
    let mut told = Told::new(&social);
    in_time(social.go_live(&s.h.account())).await.expect("live");
    told.caught_up(1).await;
    assert_eq!(s.kept(), s.there(0, 200), "all above what was kept");
    in_time(social.go_offline(&s.h.account())).await.unwrap();
}

#[tokio::test]
async fn a_walk_back_to_the_run_through_pages_without_end_fails() {
    // The provider no longer takes the cursor kept, so the run's bottom is
    // found again, walking back from the newest page. (One past the most
    // pages a walk goes is the backfill's.)
    for cursors in [1, 3] {
        let s = Scroll::synced(60).await;
        s.post(150);
        let before = s.stored();
        s.h.provider.faults().endless_pages(Some(cursors));
        let error = s.older().await.expect_err("no end");
        assert!(
            matches!(error, SocialError::EndlessPages { .. }) && !error.worth_retrying(),
            "{cursors}: {error}"
        );
        assert_eq!(s.stored(), before, "{cursors}: nothing kept");
        assert!(s.has_older().await, "{cursors}");
        s.h.provider.faults().endless_pages(None);
        s.all_older().await;
        assert_eq!(s.kept(), s.there(150, 60), "{cursors}");
    }
}

#[tokio::test]
async fn a_cursor_an_ask_went_on_from_already_fails_it() {
    // Synced while the fault was on, so the cursor kept is one of its own.
    let s = Scroll::new(60).await;
    s.h.provider.faults().endless_pages(Some(1));
    s.h.add().await;
    s.sync().await;
    let before = s.stored();
    let error = s.older().await.expect_err("no end");
    assert!(matches!(error, SocialError::EndlessPages { .. }), "{error}");
    assert_eq!(s.stored(), before, "nothing kept");
    assert!(s.has_older().await);
}

#[tokio::test]
async fn the_same_cursor_from_both_providers_of_a_conversation_does_not_go_round() {
    // Cursors are each provider's own (§7.2): two may write one alike, and
    // only the provider that gave a cursor giving it again goes round.
    let h = home().await;
    let away = away(&h).await;
    // What the person sent is all older, so that side is asked last.
    away.provider.faults().set_clock_offset(-100);
    for i in 0..100 {
        away.phone_away
            .send_dm(&away.dm, &to(&away.erin, &format!("a{i}"), "mine", None))
            .await
            .unwrap();
        away.erin_at_ada
            .send_dm(&away.dm, &to(&h.ada, &format!("e{i}"), "hers", None))
            .await
            .unwrap();
    }
    away.provider.faults().set_clock_offset(0);
    for provider in [&h.provider, &away.provider] {
        provider.set_dm_cursor_tag(&away.dm, "shared");
    }
    h.add().await;
    h.social.sync(&h.account()).await.unwrap();
    let place = away.dm.to_string();
    while h.social.has_older(&h.account(), &place).await.unwrap() {
        h.social.fetch_older(&h.account(), &place).await.unwrap();
    }
    assert_eq!(h.messages(&place).len(), 200);

    // What the person sent, asked from its newest message, gives as the
    // page below it the very cursor the other side is asked with first,
    // where that side ends.
    let (received, sent) = (&h.phone, &away.phone_away);
    let newest = sent.dm_messages(&away.dm, &PageRequest::newest()).await;
    let from = newest.unwrap().page.prev_cursor.expect("a newest message");
    let below = PageRequest::after(from.clone(), Direction::Backward);
    let page = sent.dm_messages(&away.dm, &below).await.unwrap();
    let alike = page.page.next_cursor.expect("more below");
    let below = PageRequest::after(alike.clone(), Direction::Backward);
    let page = received.dm_messages(&away.dm, &below).await.unwrap();
    assert!(!page.items.is_empty() && page.page.next_cursor.is_none());
    let change = |p: &mut SocialPlace| {
        p.cursors.side_mut(false).set_older(Some(&alike));
        p.cursors.side_mut(true).set_older(Some(&from));
    };
    h.social
        .store()
        .change_social_place(&h.account(), &place, change)
        .unwrap();

    // All of it is here already, so one ask walks both sides to their
    // beginnings.
    let page = h.social.fetch_older(&h.account(), &place).await;
    let page = page.expect("no end where none is");
    assert_eq!((page.kept, page.more), (0, false));
    assert!(!h.social.has_older(&h.account(), &place).await.unwrap());
    let path = format!("/api/dms/{place}/messages");
    let asked = |provider, cursor: &str| {
        let cursor = format!("cursor={cursor}");
        requests_to(provider, &path)
            .iter()
            .filter(|r| r.query.as_deref().is_some_and(|q| q.contains(&cursor)))
            .count()
    };
    // Each once here, and once by the ask.
    assert_eq!(asked(&h.provider, &alike), 2, "the side received");
    assert_eq!(asked(&away.provider, &from), 2, "the side sent");
}
