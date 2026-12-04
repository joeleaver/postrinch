//! A place whose run was forgotten (store format 8) is read again.

use super::Scroll;

#[tokio::test]
async fn a_place_whose_run_was_forgotten_is_read_again_and_keeps_all() {
    let s = Scroll::synced(230).await;
    s.all_older().await;
    let all = s.there(0, 230);
    assert_eq!(s.kept(), all);
    assert!(!s.has_older().await);
    let before = s.stored();

    s.change_cursors(|c| assert!(c.runs_forgotten()));
    let asked = s.asked();
    // The next sync reads its newest page, which begins a run.
    s.sync().await;
    assert_eq!(s.asked() - asked, 1);
    assert!(s.stored().cursors.side(false).run().is_some());
    assert!(s.has_older().await, "what is below is not known to be here");
    let mut asks = 1;
    while s.older().await.expect("a page").more {
        asks += 1;
    }
    // The fake's pages are of 50: the 180 below the newest page come again
    // in four, and as none is new, one ask goes on through all of them.
    assert_eq!((s.asked() - asked - 1, asks), (4, 1));
    assert_eq!(s.kept(), all, "nothing lost, nothing added");
    assert!(!s.has_older().await);
    let after = s.stored();
    assert_eq!(after.read_marker, before.read_marker);
    assert_eq!(after.last_activity, before.last_activity);
}
