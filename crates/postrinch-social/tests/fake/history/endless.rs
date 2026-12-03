//! A provider whose pages never end: a cursor that comes back, or pages
//! that go on for ever, are no end of a place's history. A walk through
//! them fails, and keeps nothing, rather than going on for ever or taking
//! where it stopped for the beginning.

use postrinch_social::{LiveOptions, SocialError};

use super::{Scroll, in_time};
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
