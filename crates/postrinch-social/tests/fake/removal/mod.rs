//! When a group is the person's no longer (§5.7 *My groups*, §8): only
//! what says so forgets it. Any other answer keeps the group, its pointer
//! at home, its channels and their messages.

mod members;

use postrinch_ofscp::Endpoint;
use postrinch_ofscp::ofscp_core::wire::{
    FollowCreateRequest, GroupPointerRequest, JoinPolicy, Tier,
};
use postrinch_ofscp::ofscp_core::{LocalId, ObjectRef, ObjectUri};
use postrinch_ofscp_fake::FakeProvider;
use postrinch_store::GroupFound;

use crate::common::{Home, PASSWORD, channel_uri, group_uri, home};

/// Answers that are not, or may not be, a removal, from a provider not
/// known to send `federation_denied`. The last is of no registry code.
const UNCLEAR: [(u16, Option<&str>); 8] = [
    (403, None),
    (403, Some("federation_denied")),
    (403, Some("invite_required")),
    (403, Some("not_found")),
    (404, None),
    (404, Some("forbidden")),
    (404, Some("gone_fishing")),
    (403, Some("gone_fishing")),
];

/// Ada, synced, with a group of Dan's on another provider and a message in
/// its channel.
struct Away {
    h: Home,
    away: FakeProvider,
    group: LocalId,
    channel: LocalId,
}

impl Away {
    async fn new() -> Self {
        let h = home().await;
        let away = FakeProvider::start().await.unwrap();
        let dan = away.add_user("dan", PASSWORD);
        let group = away.create_group(&dan, "Away");
        let channel = away.create_channel(&group, "general");
        away.add_member(&group, &h.ada, "member");
        away.post_as(&dan, &group, &channel, "first");
        let it = Self {
            h,
            away,
            group,
            channel,
        };
        it.point().await;
        it.h.add().await;
        it.assert_kept("to begin with").await;
        it
    }

    fn object(&self) -> ObjectUri {
        ObjectUri::canonicalize(&self.uri()).unwrap()
    }

    fn uri(&self) -> String {
        group_uri(&self.away, &self.group)
    }

    fn place(&self) -> String {
        channel_uri(&self.away, &self.group, &self.channel)
    }

    /// The path of the group, or of what is under it.
    fn path(&self, rest: &str) -> String {
        format!("/api/groups/{}{rest}", self.group)
    }

    async fn point(&self) {
        let request = GroupPointerRequest { role: None };
        self.h
            .phone
            .put_group_pointer(&self.object(), &request)
            .await
            .unwrap();
    }

    async fn unpoint(&self) {
        self.h
            .phone
            .delete_group_pointer(&self.object())
            .await
            .unwrap();
    }

    /// Ada leaves on her phone, which drops the pointer.
    async fn leave_elsewhere(&self) {
        let endpoint = Endpoint::new(self.away.authority());
        let identity = self.h.phone.identity().clone();
        let phone = self.h.transport.client(identity, endpoint);
        phone.leave(&self.group).await.expect("left");
        self.unpoint().await;
    }

    async fn sync(&self) {
        self.h.social.sync(&self.h.account()).await.expect("syncs");
    }

    async fn pointers(&self) -> usize {
        self.h.phone.my_groups().await.unwrap().groups.len()
    }

    /// The group, its channel and its message are here, and the pointer at
    /// home.
    async fn assert_kept(&self, case: &str) {
        assert_eq!(self.pointers().await, 1, "the pointer: {case}");
        self.assert_here(case);
    }

    fn assert_here(&self, case: &str) {
        let account = self.h.account();
        let store = self.h.social.store();
        let group = store.social_group(&account, &self.uri()).unwrap();
        let found = group.map(|g| g.found);
        assert_eq!(found, Some(GroupFound::Member), "the group: {case}");
        let place = store.social_place(&account, &self.place()).unwrap();
        assert!(place.is_some(), "the channel: {case}");
        assert_eq!(self.h.messages(&self.place()).len(), 1, "{case}");
    }

    async fn assert_forgotten(&self) {
        let account = self.h.account();
        let store = self.h.social.store();
        assert_eq!(self.pointers().await, 0);
        assert!(store.social_groups(&account).unwrap().is_empty());
        assert!(store.social_places(&account).unwrap().is_empty());
        assert!(self.h.messages(&self.place()).is_empty());
    }

    async fn follow(&self) {
        let request = FollowCreateRequest {
            channel: ObjectRef::Uri(ObjectUri::canonicalize(&self.place()).unwrap()),
            group_id: None,
        };
        self.h.phone.follow(&request).await.unwrap();
    }

    /// A provider that has sent `federation_denied`, and takes Ada again.
    async fn known(&self) {
        self.away.faults().deny_federation(true);
        self.sync().await;
        self.away.faults().deny_federation(false);
    }
}

#[tokio::test]
async fn a_listed_groups_unclear_answer_keeps_it() {
    let a = Away::new().await;
    for (status, code) in UNCLEAR {
        a.away.faults().answer_ending(&a.path(""), status, code);
        a.sync().await;
        a.assert_kept(&format!("{status} {code:?}")).await;
    }
}

#[tokio::test]
async fn forbidden_from_a_provider_not_known_to_deny_by_name_keeps_the_group() {
    let a = Away::new().await;
    a.away
        .faults()
        .answer_ending(&a.path(""), 403, Some("forbidden"));
    a.sync().await;
    a.assert_kept("forbidden").await;
    // The code with another status teaches nothing.
    a.away
        .faults()
        .answer_ending(&a.path(""), 404, Some("federation_denied"));
    a.sync().await;
    a.away
        .faults()
        .answer_ending(&a.path(""), 403, Some("forbidden"));
    a.sync().await;
    a.assert_kept("forbidden again").await;
}

#[tokio::test]
async fn forbidden_from_a_provider_that_has_denied_by_name_forgets_the_group() {
    let a = Away::new().await;
    a.known().await;
    a.assert_kept("denied").await;
    a.away
        .faults()
        .answer_ending(&a.path(""), 403, Some("forbidden"));
    a.sync().await;
    a.assert_forgotten().await;
}

#[tokio::test]
async fn what_a_provider_has_sent_outlives_the_engine() {
    let a = Away::new().await;
    a.known().await;
    // The documents kept of the provider are written again after.
    a.sync().await;
    let social = a.h.social_with_keys(a.h.keys.clone());
    a.away
        .faults()
        .answer_ending(&a.path(""), 403, Some("forbidden"));
    social.sync(&a.h.account()).await.expect("syncs");
    a.assert_forgotten().await;
}

#[tokio::test]
async fn one_providers_denial_says_nothing_of_another() {
    let a = Away::new().await;
    let other = Away::new().await;
    other.known().await;
    // Home's, too: it says so of a provider it denies itself.
    a.h.provider
        .faults()
        .answer_ending("/api/me/read-markers", 403, Some("federation_denied"));
    let _ = a.h.social.sync(&a.h.account()).await;
    a.h.provider.faults().answer_as_usual();
    a.away
        .faults()
        .answer_ending(&a.path(""), 403, Some("forbidden"));
    a.sync().await;
    a.assert_kept("forbidden").await;
}

#[tokio::test]
async fn a_group_that_is_not_there_is_forgotten() {
    let a = Away::new().await;
    a.away
        .faults()
        .answer_ending(&a.path(""), 404, Some("not_found"));
    a.sync().await;
    a.assert_forgotten().await;
}

#[tokio::test]
async fn a_denied_provider_keeps_all_that_is_here_until_it_takes_the_person_again() {
    let a = Away::new().await;
    a.follow().await;
    a.away.faults().deny_federation(true);
    for _ in 0..2 {
        a.sync().await;
        a.assert_kept("denied").await;
    }
    a.away.faults().deny_federation(false);
    a.sync().await;
    a.assert_kept("taken again").await;
}

#[tokio::test]
async fn a_channel_list_out_of_reach_keeps_the_channels() {
    let a = Away::new().await;
    a.known().await;
    for (status, code) in UNCLEAR
        .into_iter()
        .chain([(403, Some("forbidden")), (404, Some("not_found"))])
    {
        let path = a.path("/channels");
        a.away.faults().answer_ending(&path, status, code);
        a.sync().await;
        a.assert_kept(&format!("{status} {code:?}")).await;
    }
}

#[tokio::test]
async fn messages_out_of_reach_stay() {
    let a = Away::new().await;
    for (status, code) in [(403, Some("forbidden")), (404, Some("not_found"))] {
        a.away.faults().answer_ending("/messages", status, code);
        a.sync().await;
        a.assert_kept(&format!("{status} {code:?}")).await;
    }
}

#[tokio::test]
async fn a_group_home_does_not_list_is_kept_on_an_unclear_answer() {
    let a = Away::new().await;
    for (status, code) in UNCLEAR
        .into_iter()
        .filter(|(_, code)| *code != Some("federation_denied"))
        .chain([(403, Some("forbidden")), (403, Some("federation_denied"))])
    {
        a.unpoint().await;
        a.away.faults().answer_ending(&a.path(""), status, code);
        a.sync().await;
        a.assert_here(&format!("{status} {code:?}"));
    }
    // It is listed again once the provider answers.
    a.away.faults().answer_as_usual();
    a.sync().await;
    a.assert_kept("answered").await;
}

#[tokio::test]
async fn a_group_home_does_not_list_is_forgotten_on_a_removal() {
    for known in [false, true] {
        let a = Away::new().await;
        let (status, code) = if known {
            a.known().await;
            (403, "forbidden")
        } else {
            (404, "not_found")
        };
        a.unpoint().await;
        a.away
            .faults()
            .answer_ending(&a.path(""), status, Some(code));
        a.sync().await;
        a.assert_forgotten().await;
    }
}

#[tokio::test]
async fn a_followed_channel_of_a_group_forgotten_is_kept_when_refused() {
    let a = Away::new().await;
    a.follow().await;
    a.sync().await;
    a.known().await;
    a.away.faults().answer_ending("", 403, Some("forbidden"));
    for _ in 0..2 {
        a.sync().await;
        assert_eq!(a.pointers().await, 0);
        assert_eq!(a.h.messages(&a.place()).len(), 1);
    }
}

#[tokio::test]
async fn a_channel_unfollowed_goes_though_its_group_is_refused() {
    let a = Away::new().await;
    a.away.configure_group(&a.group, |g| g.tier = Tier::Public);
    let other = a.away.create_channel(&a.group, "other");
    for channel in [&a.channel, &other] {
        a.away.configure_channel(channel, |c| c.tier = Tier::Public);
    }
    a.follow().await;
    let other = channel_uri(&a.away, &a.group, &other);
    let other = ObjectRef::Uri(ObjectUri::canonicalize(&other).unwrap());
    let request = FollowCreateRequest {
        channel: other.clone(),
        group_id: None,
    };
    a.h.phone.follow(&request).await.unwrap();
    a.leave_elsewhere().await;
    a.sync().await;
    let places = || {
        let store = a.h.social.store();
        store.social_places(&a.h.account()).unwrap().len()
    };
    assert_eq!(places(), 2);
    a.h.phone.unfollow(&other).await.unwrap();
    a.away.faults().answer_ending(&a.path(""), 403, None);
    a.sync().await;
    assert_eq!(places(), 1);
    assert_eq!(a.h.messages(&a.place()).len(), 1);
    let groups = a.h.social.store().social_groups(&a.h.account()).unwrap();
    assert_eq!(groups.len(), 1, "the followed channel's");
}

#[tokio::test]
async fn a_followed_channel_is_kept_unless_it_is_not_there() {
    let a = Away::new().await;
    a.away.configure_group(&a.group, |g| g.tier = Tier::Public);
    a.away
        .configure_channel(&a.channel, |c| c.tier = Tier::Public);
    a.follow().await;
    // Followed without being in the group, from here on.
    a.leave_elsewhere().await;
    a.sync().await;
    let store = a.h.social.store();
    let group = || {
        let group = store.social_group(&a.h.account(), &a.uri()).unwrap();
        group.map(|g| g.found)
    };
    assert_eq!(group(), Some(GroupFound::Followed));
    let path = a.path(&format!("/channels/{}", a.channel));
    for (status, code) in UNCLEAR.into_iter().chain([(403, Some("forbidden"))]) {
        a.away.faults().answer_ending(&path, status, code);
        a.sync().await;
        assert_eq!(group(), Some(GroupFound::Followed), "{status} {code:?}");
        assert_eq!(a.h.messages(&a.place()).len(), 1, "{status} {code:?}");
    }
    a.away.faults().answer_ending(&path, 404, Some("not_found"));
    a.sync().await;
    assert_eq!(group(), None);
    assert!(a.h.messages(&a.place()).is_empty());
}

#[tokio::test]
async fn a_request_to_join_is_dropped_only_when_the_group_is_not_there() {
    let h = home().await;
    let away = FakeProvider::start().await.unwrap();
    let dan = away.add_user("dan", PASSWORD);
    let group = away.create_group(&dan, "Away");
    away.configure_group(&group, |g| {
        g.tier = Tier::Public;
        g.join_policy = JoinPolicy::Request;
    });
    h.add().await;
    let uri = group_uri(&away, &group);
    h.social
        .join_group(&h.account(), &uri, None)
        .await
        .expect("asked");
    let found = || {
        let kept = h.social.store().social_group(&h.account(), &uri).unwrap();
        kept.map(|g| g.found)
    };
    let path = format!("/api/groups/{group}");
    for (status, code) in UNCLEAR.into_iter().chain([(403, Some("forbidden"))]) {
        away.faults().answer_ending(&path, status, code);
        h.social.sync(&h.account()).await.expect("syncs");
        assert_eq!(found(), Some(GroupFound::Asked), "{status} {code:?}");
    }
    away.faults().answer_ending(&path, 404, Some("not_found"));
    h.social.sync(&h.account()).await.expect("syncs");
    assert_eq!(found(), None);
}

#[tokio::test]
async fn a_group_at_home_is_kept_on_an_unclear_answer_and_goes_once_left() {
    for listed in [true, false] {
        let h = home().await;
        let (bob, group, channel) = h.bob_with_group();
        h.provider.post_as(&bob, &group, &channel, "hello");
        h.add().await;
        let place = channel_uri(&h.provider, &group, &channel);
        let path = format!("/api/groups/{group}");
        if !listed {
            h.phone.leave(&group).await.expect("left");
        }
        for (status, code) in UNCLEAR {
            h.provider.faults().answer_ending(&path, status, code);
            h.social.sync(&h.account()).await.expect("syncs");
            assert_eq!(h.messages(&place).len(), 1, "{listed} {status} {code:?}");
        }
        h.provider.faults().answer_as_usual();
        if listed {
            h.phone.leave(&group).await.expect("left");
        }
        // Home lists every member: its own `forbidden` is no policy's.
        h.social.sync(&h.account()).await.expect("syncs");
        let store = h.social.store();
        assert!(store.social_groups(&h.account()).unwrap().is_empty());
        assert!(h.messages(&place).is_empty());
    }
}

#[tokio::test]
async fn a_group_at_home_left_goes_though_its_member_list_is_closed() {
    let h = home().await;
    let (bob, group, channel) = h.bob_with_group();
    h.provider
        .configure_group(&group, |g| g.tier = Tier::Public);
    h.provider.post_as(&bob, &group, &channel, "hello");
    h.add().await;
    h.phone.leave(&group).await.expect("left");
    let members = format!("/api/groups/{group}/members");
    h.provider.faults().answer_ending(&members, 403, None);
    h.social.sync(&h.account()).await.expect("syncs");
    let place = channel_uri(&h.provider, &group, &channel);
    assert_eq!(h.messages(&place).len(), 1, "unclear");
    h.provider
        .faults()
        .answer_ending(&members, 403, Some("forbidden"));
    h.social.sync(&h.account()).await.expect("syncs");
    assert!(h.messages(&place).is_empty());
}

/// Wait for `done`, which follows from what a live session hears.
async fn until(mut done: impl AsyncFnMut() -> bool) {
    for _ in 0..200 {
        if done().await {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    panic!("it never came about");
}

#[tokio::test]
async fn a_refused_authenticate_teaches_it_too() {
    let a = Away::new().await;
    // Over REST it says nothing by name: only the socket can tell.
    a.away.faults().answer_ending("", 403, None);
    a.away.faults().deny_federation(true);
    a.h.social.go_live(&a.h.account()).await.expect("live");
    let domain = a.away.authority().to_string();
    let store = a.h.social.store().clone();
    until(async || store.sends_federation_denied(&domain).unwrap()).await;
    a.h.social.go_offline(&a.h.account()).await.unwrap();
    a.assert_kept("denied").await;
}
