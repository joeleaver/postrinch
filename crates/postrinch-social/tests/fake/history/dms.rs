//! Scrolling back through a private conversation with someone on another
//! provider, whose messages are in two places (§7.4).

use crate::common::{home, requests_to};
use crate::live::dms::{away, to};

#[tokio::test]
async fn each_side_is_gone_back_through_to_its_own_beginning() {
    let h = home().await;
    let away = away(&h).await;
    // What the person sent is all older, so hers goes back the least far.
    away.provider.faults().set_clock_offset(-100);
    for i in 0..60 {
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
    h.add().await;
    h.social.sync(&h.account()).await.unwrap();
    let place = away.dm.to_string();
    let stored = || {
        h.social
            .store()
            .social_place(&h.account(), &place)
            .unwrap()
            .unwrap()
    };
    let before = stored();
    assert_eq!(h.messages(&place).len(), 100, "a page from each");

    // One side at a time, each from its own provider.
    let page = h.social.fetch_older(&h.account(), &place).await.unwrap();
    assert_eq!((page.kept, page.more), (10, true));
    let one = stored().cursors;
    assert!(
        one.side(false).is_complete() && !one.side(true).is_complete(),
        "{one:?}"
    );
    let page = h.social.fetch_older(&h.account(), &place).await.unwrap();
    assert_eq!((page.kept, page.more), (10, false));

    let kept = h.messages(&place);
    assert_eq!(kept.len(), 120);
    let mine = kept.iter().filter(|m| m.author == h.account()).count();
    assert_eq!(mine, 60);
    let after = stored();
    assert_eq!(
        after.cursors.side(false).resume(),
        before.cursors.side(false).resume()
    );
    assert_eq!(
        after.cursors.side(true).resume(),
        before.cursors.side(true).resume()
    );
    assert_eq!(after.last_activity, before.last_activity);
    assert!(!h.social.has_older(&h.account(), &place).await.unwrap());
    for provider in [&h.provider, &away.provider] {
        let path = format!("/api/dms/{place}/messages");
        let older = requests_to(provider, &path)
            .iter()
            .filter(|r| r.query.as_deref().is_some_and(|q| q.contains("cursor=")))
            .count();
        assert_eq!(older, 1);
    }
}

#[tokio::test]
async fn a_conversation_only_started_has_nothing_older() {
    let h = home().await;
    let away = away(&h).await;
    h.add().await;
    let place = h
        .social
        .start_conversation(&h.account(), &away.erin.to_string())
        .await
        .unwrap();
    let page = h.social.fetch_older(&h.account(), &place).await.unwrap();
    assert_eq!((page.kept, page.more), (0, false));
}
