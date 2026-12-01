//! Places whose removal was interrupted, and places that do not read.

use super::Scroll;

#[tokio::test]
async fn a_place_whose_removal_was_interrupted_is_read_again_when_it_is_listed() {
    for writes in [1, 20, 61] {
        let s = Scroll::synced(60).await;
        s.all_older().await;
        assert!(!s.has_older().await);
        let store = s.h.social.store();
        store.fail_writes_after(Some(writes));
        let removed = store.remove_social_place(&s.h.account(), &s.place);
        store.fail_writes_after(None);
        assert!(removed.is_err(), "interrupted after {writes}");
        assert_eq!(s.kept().len(), 61 - writes);

        s.sync().await;
        let (_social, mut told) = s.go_live().await;
        told.caught_up(1).await;
        s.all_older().await;
        assert_eq!(s.kept(), s.there(0, 60), "interrupted after {writes}");
    }
}

#[tokio::test]
async fn a_place_that_does_not_read_is_left_out_of_a_sync() {
    let s = Scroll::synced(3).await;
    let kept = s.kept();
    s.h.social
        .store()
        .spoil_social_place(&s.h.account(), &s.place);
    s.post(1);
    let synced = s.h.social.sync(&s.h.account()).await.unwrap();
    assert_eq!((synced.places, synced.skipped), (0, 1));
    assert_eq!(s.kept(), kept, "its messages stay");
}
