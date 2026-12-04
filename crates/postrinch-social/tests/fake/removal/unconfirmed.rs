//! A group kept as the person's whose provider will not say whether they
//! still are is marked unconfirmed, and kept whole; reading it again
//! clears the mark. Home's own list is never doubted.

use postrinch_ofscp::ofscp_core::wire::Tier;

use super::{Away, UNCLEAR};
use crate::common::home;

/// Whether the group at `uri` is kept, and kept as unconfirmed.
fn unconfirmed(h: &crate::common::Home, uri: &str) -> Option<bool> {
    let kept = h.social.store().social_group(&h.account(), uri).unwrap();
    kept.map(|g| g.unconfirmed)
}

#[tokio::test]
async fn a_listed_group_elsewhere_that_will_not_answer_is_unconfirmed_until_it_does() {
    let a = Away::new().await;
    assert_eq!(unconfirmed(&a.h, &a.uri()), Some(false));
    for (status, code) in UNCLEAR {
        a.away.faults().answer_ending(&a.path(""), status, code);
        a.sync().await;
        a.assert_kept(&format!("{status} {code:?}")).await;
        assert_eq!(unconfirmed(&a.h, &a.uri()), Some(true), "{status} {code:?}");
    }
    a.away.faults().answer_as_usual();
    a.sync().await;
    assert_eq!(unconfirmed(&a.h, &a.uri()), Some(false), "read again");
}

#[tokio::test]
async fn a_group_home_does_not_list_is_unconfirmed_when_it_will_not_answer() {
    let a = Away::new().await;
    a.unpoint().await;
    a.away.faults().answer_ending(&a.path(""), 403, None);
    a.sync().await;
    a.assert_here("refused");
    assert_eq!(unconfirmed(&a.h, &a.uri()), Some(true));
    // Read again, the person is found a member: the pointer is written
    // again, and the mark goes.
    a.away.faults().answer_as_usual();
    a.sync().await;
    a.assert_kept("answered").await;
    assert_eq!(unconfirmed(&a.h, &a.uri()), Some(false));
}

#[tokio::test]
async fn a_member_list_closed_to_the_person_leaves_the_group_unconfirmed() {
    let a = Away::new().await;
    a.away.configure_group(&a.group, |g| g.tier = Tier::Public);
    a.away.faults().omit_membership(true);
    a.unpoint().await;
    a.away
        .faults()
        .answer_ending(&a.path("/members"), 403, None);
    a.sync().await;
    a.assert_here("closed");
    assert_eq!(unconfirmed(&a.h, &a.uri()), Some(true));
}

#[tokio::test]
async fn a_group_home_lists_by_membership_is_never_unconfirmed() {
    let h = home().await;
    let (_bob, group, _channel) = h.bob_with_group();
    h.add().await;
    let uri = crate::common::group_uri(&h.provider, &group);
    h.provider
        .faults()
        .answer_ending(&format!("/api/groups/{group}"), 403, None);
    h.social.sync(&h.account()).await.expect("syncs");
    assert_eq!(unconfirmed(&h, &uri), Some(false));
}

/// A refused signature is a key or clock trouble, and may clear up: the
/// group is kept as it is, and not marked.
#[tokio::test]
async fn a_signature_refused_elsewhere_does_not_mark_the_group() {
    let a = Away::new().await;
    a.away
        .faults()
        .answer_ending(&a.path(""), 401, Some("unauthorized"));
    a.sync().await;
    a.assert_kept("signature refused").await;
    assert_eq!(unconfirmed(&a.h, &a.uri()), Some(false));
}

/// A mark set while home did not list a group of its own goes once home
/// lists it again, though the group itself will not answer.
#[tokio::test]
async fn home_listing_its_own_group_clears_a_mark_set_before() {
    let h = home().await;
    let (_bob, group, _channel) = h.bob_with_group();
    h.add().await;
    let uri = crate::common::group_uri(&h.provider, &group);
    let store = h.social.store();
    let kept = store.social_group(&h.account(), &uri).unwrap().unwrap();
    store
        .put_social_group(&postrinch_store::SocialGroup {
            unconfirmed: true,
            ..kept
        })
        .unwrap();
    h.provider
        .faults()
        .answer_ending(&format!("/api/groups/{group}"), 403, None);
    h.social.sync(&h.account()).await.expect("syncs");
    assert_eq!(unconfirmed(&h, &uri), Some(false));
}
