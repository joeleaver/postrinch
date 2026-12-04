//! Leaving a group, which its provider is told of, and removing one from
//! the list, which nobody is: either way it goes from home's list and from
//! here, its channels from the views, and a sync does not bring it back.

use postrinch_social::SocialError;
use postrinch_store::{GroupRef, PlaceRef, ReadAs, SocialCount, SocialFilters, SocialView};

use super::Away;
use crate::common::{channel_uri, group_uri, home, requests_to};

/// A view of the group and its channel, and one of the channel alone.
fn views(a: &Away) {
    let store = a.h.social.store();
    let view = |id: &str, groups: Vec<GroupRef>| SocialView {
        id: id.into(),
        order: 1,
        name: id.into(),
        places: vec![PlaceRef {
            account: a.h.account(),
            id: a.place(),
        }],
        groups,
        filters: SocialFilters::default(),
        read_as: ReadAs::Stream,
        replies: Default::default(),
        count: SocialCount::Unread,
    };
    let group = GroupRef {
        account: a.h.account(),
        uri: a.uri(),
    };
    store.put_social_view(&view("both", vec![group])).unwrap();
    store.put_social_view(&view("channel", vec![])).unwrap();
}

/// The views are there, with nothing of the group in them.
fn assert_views_emptied(a: &Away) {
    let store = a.h.social.store();
    for id in ["both", "channel"] {
        let view = store.social_view(id).unwrap().expect("a view stays");
        assert!(view.places.is_empty() && view.groups.is_empty(), "{id}");
    }
}

#[tokio::test]
async fn leaving_a_group_elsewhere_tells_its_provider_and_forgets_it_everywhere() {
    let a = Away::new().await;
    views(&a);
    a.h.social
        .leave_group(&a.h.account(), &a.uri())
        .await
        .expect("left");
    assert!(!a.away.roles(&a.group).contains_key(&a.h.ada), "left there");
    a.assert_forgotten().await;
    assert_views_emptied(&a);
    a.sync().await;
    a.assert_forgotten().await;
}

/// A channel of the group the person follows stays, with its messages and
/// in their views, as home's follows bring it back: the question to leave
/// says so (`social_leave::question`).
#[tokio::test]
async fn a_followed_channel_stays_when_its_group_is_left() {
    let a = Away::new().await;
    a.follow().await;
    a.sync().await;
    views(&a);
    a.h.social
        .leave_group(&a.h.account(), &a.uri())
        .await
        .expect("left");
    let store = a.h.social.store();
    assert!(store.social_groups(&a.h.account()).unwrap().is_empty());
    let kept = store.social_place(&a.h.account(), &a.place()).unwrap();
    assert!(kept.is_some_and(|p| p.followed), "the channel stays");
    assert_eq!(a.h.messages(&a.place()).len(), 1);
    let view = store.social_view("channel").unwrap().expect("a view");
    assert_eq!(view.places.len(), 1, "still in the view");
}

#[tokio::test]
async fn leaving_a_group_at_home_forgets_it() {
    let h = home().await;
    let (bob, group, channel) = h.bob_with_group();
    h.provider.post_as(&bob, &group, &channel, "hello");
    h.add().await;
    let place = channel_uri(&h.provider, &group, &channel);
    h.social
        .leave_group(&h.account(), &group_uri(&h.provider, &group))
        .await
        .expect("left");
    assert!(!h.provider.roles(&group).contains_key(&h.ada));
    assert!(
        h.social
            .store()
            .social_groups(&h.account())
            .unwrap()
            .is_empty()
    );
    assert!(h.messages(&place).is_empty());
    h.social.sync(&h.account()).await.expect("syncs");
    assert!(
        h.social
            .store()
            .social_groups(&h.account())
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn the_owner_is_refused_in_words_of_their_own_and_keeps_the_group() {
    let h = home().await;
    let group = h.provider.create_group(&h.ada, "Mine");
    let channel = h.provider.create_channel(&group, "general");
    h.provider.post_as(&h.ada, &group, &channel, "hello");
    h.add().await;
    let uri = group_uri(&h.provider, &group);
    let refused = h.social.leave_group(&h.account(), &uri).await;
    match refused {
        Err(SocialError::OwnerCannotLeave {
            group,
            provider,
            detail,
        }) => {
            assert_eq!(group, uri);
            assert_eq!(provider, h.provider.authority().to_string());
            assert_eq!(
                detail.as_deref(),
                Some("the owner must transfer ownership before leaving")
            );
        }
        other => panic!("not the owner's refusal: {other:?}"),
    }
    assert!(h.provider.roles(&group).contains_key(&h.ada));
    let kept = h.social.store().social_group(&h.account(), &uri).unwrap();
    assert!(kept.is_some());
    assert_eq!(
        h.messages(&channel_uri(&h.provider, &group, &channel))
            .len(),
        1
    );
}

#[tokio::test]
async fn a_pointer_home_keeps_keeps_the_group_until_leaving_again_finishes() {
    let a = Away::new().await;
    // Only the pointer's path at home ends in the group's id.
    let id = a.group.to_string();
    a.h.provider.faults().answer_ending(&id, 503, None);
    let left = a.h.social.leave_group(&a.h.account(), &a.uri()).await;
    assert!(
        matches!(left, Err(SocialError::LeftButListed { .. })),
        "{left:?}"
    );
    assert!(!a.away.roles(&a.group).contains_key(&a.h.ada), "left there");
    assert_eq!(a.pointers().await, 1);
    a.assert_here("still listed");
    a.h.provider.faults().answer_as_usual();
    a.h.social
        .leave_group(&a.h.account(), &a.uri())
        .await
        .expect("left again");
    a.assert_forgotten().await;
}

#[tokio::test]
async fn removing_a_group_tells_no_one_and_takes_it_off_every_list() {
    let a = Away::new().await;
    views(&a);
    a.away.faults().answer_ending(&a.path(""), 403, None);
    a.sync().await;
    a.h.social
        .remove_group(&a.h.account(), &a.uri())
        .await
        .expect("removed");
    let leaves = requests_to(&a.away, &a.path("/leave"));
    assert!(leaves.is_empty(), "the provider is told nothing");
    assert!(a.away.roles(&a.group).contains_key(&a.h.ada), "still in it");
    a.assert_forgotten().await;
    assert_views_emptied(&a);
    a.away.faults().answer_as_usual();
    a.sync().await;
    a.assert_forgotten().await;
}

#[tokio::test]
async fn a_removal_home_refuses_forgets_nothing() {
    let a = Away::new().await;
    let id = a.group.to_string();
    a.h.provider.faults().answer_ending(&id, 503, None);
    let removed = a.h.social.remove_group(&a.h.account(), &a.uri()).await;
    assert!(removed.is_err());
    a.h.provider.faults().answer_as_usual();
    a.assert_kept("refused").await;
}

/// A channel of the group whose record here does not read goes from the
/// views with it, as one that reads does.
#[tokio::test]
async fn leaving_takes_a_channel_that_does_not_read_from_the_views() {
    let a = Away::new().await;
    views(&a);
    a.h.social
        .store()
        .spoil_social_place(&a.h.account(), &a.place());
    a.h.social
        .leave_group(&a.h.account(), &a.uri())
        .await
        .expect("left");
    assert_views_emptied(&a);
}

/// Left, but not forgotten here: the person is told both.
#[tokio::test]
async fn a_leave_not_forgotten_here_says_it_was_left() {
    let a = Away::new().await;
    let store = a.h.social.store();
    store.fail_writes_after(Some(0));
    let left = a.h.social.leave_group(&a.h.account(), &a.uri()).await;
    store.fail_writes_after(None);
    assert!(
        matches!(left, Err(SocialError::LeftButKept { .. })),
        "{left:?}"
    );
    assert!(!a.away.roles(&a.group).contains_key(&a.h.ada), "left there");
}
