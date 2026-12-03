//! A request to join a group elsewhere (§5.7): dropped only when the
//! group is not there, and then the channels of it followed are kept
//! apart from it.

use postrinch_ofscp::ofscp_core::wire::{FollowCreateRequest, JoinPolicy, Tier};
use postrinch_ofscp::ofscp_core::{LocalId, ObjectRef, ObjectUri};
use postrinch_ofscp_fake::FakeProvider;
use postrinch_store::GroupFound;

use super::UNCLEAR;
use crate::common::{Home, PASSWORD, channel_uri, group_uri, home};

/// Ada, synced, having asked to join a public group of Dan's elsewhere,
/// with a public channel and a message in it.
struct Asked {
    h: Home,
    away: FakeProvider,
    group: LocalId,
    channel: LocalId,
}

impl Asked {
    async fn new() -> Self {
        let h = home().await;
        let away = FakeProvider::start().await.unwrap();
        let dan = away.add_user("dan", PASSWORD);
        let group = away.create_group(&dan, "Away");
        away.configure_group(&group, |g| {
            g.tier = Tier::Public;
            g.join_policy = JoinPolicy::Request;
        });
        let channel = away.create_channel(&group, "general");
        away.configure_channel(&channel, |c| c.tier = Tier::Public);
        away.post_as(&dan, &group, &channel, "first");
        h.add().await;
        let it = Self {
            h,
            away,
            group,
            channel,
        };
        it.h.social
            .join_group(&it.h.account(), &it.uri(), None)
            .await
            .expect("asked");
        assert_eq!(it.found(), Some(GroupFound::Asked));
        it
    }

    fn uri(&self) -> String {
        group_uri(&self.away, &self.group)
    }

    fn place(&self) -> String {
        channel_uri(&self.away, &self.group, &self.channel)
    }

    fn found(&self) -> Option<GroupFound> {
        let store = self.h.social.store();
        let kept = store.social_group(&self.h.account(), &self.uri()).unwrap();
        kept.map(|g| g.found)
    }

    async fn sync(&self) {
        self.h.social.sync(&self.h.account()).await.expect("syncs");
    }

    /// The group answers `status` with `code` to being read.
    fn answer(&self, status: u16, code: Option<&str>) {
        let path = format!("/api/groups/{}", self.group);
        self.away.faults().answer_ending(&path, status, code);
    }
}

#[tokio::test]
async fn a_request_to_join_is_dropped_only_when_the_group_is_not_there() {
    let a = Asked::new().await;
    for (status, code) in UNCLEAR.into_iter().chain([(403, Some("forbidden"))]) {
        a.answer(status, code);
        a.sync().await;
        assert_eq!(a.found(), Some(GroupFound::Asked), "{status} {code:?}");
    }
    a.answer(404, Some("not_found"));
    a.sync().await;
    assert_eq!(a.found(), None);
}

#[tokio::test]
async fn a_followed_channel_of_an_asked_group_not_there_is_kept() {
    let a = Asked::new().await;
    let request = FollowCreateRequest {
        channel: ObjectRef::Uri(ObjectUri::canonicalize(&a.place()).unwrap()),
        group_id: None,
    };
    a.h.phone.follow(&request).await.unwrap();
    a.sync().await;
    let (account, store) = (a.h.account(), a.h.social.store());
    let kept = store.social_place(&account, &a.place()).unwrap();
    assert_eq!(kept.and_then(|p| p.group), Some(a.uri()), "kept under it");
    // What is kept only here: forgetting the place would lose it, though
    // the sync reads the channel and its messages again.
    store
        .change_social_place(&account, &a.place(), |p| p.muted = true)
        .unwrap();

    a.answer(404, Some("not_found"));
    a.sync().await;
    assert_eq!(a.found(), None, "the group is gone");
    let place = store.social_place(&account, &a.place()).unwrap();
    assert!(place.is_some_and(|p| p.followed && p.muted), "the channel");
    assert_eq!(a.h.messages(&a.place()).len(), 1);
}
