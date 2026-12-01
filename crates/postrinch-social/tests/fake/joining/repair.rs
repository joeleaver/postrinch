//! What a sync makes of groups joined or asked that home does not list,
//! when their providers answer less than they might: a group not read
//! after joining, a provider that keeps `membership` to itself (§5.5), one
//! that refuses the signature, a long member list, and a group closed to
//! outsiders while a request waits (§5.7).

use postrinch_ofscp::ofscp_core::wire::{InviteCreateRequest, JoinPolicy, Tier};
use postrinch_ofscp::ofscp_core::{Actor, LocalId};
use postrinch_ofscp_fake::FakeProvider;
use postrinch_social::JoinAnswer;
use postrinch_store::GroupFound;

use super::{away_group, bobs_group, drop_pointer, found, invite_link, leave_elsewhere, pointers};
use crate::common::{channel_uri, group_uri, home};

#[tokio::test]
async fn a_group_not_read_after_redeeming_is_kept_and_read_later() {
    let h = home().await;
    h.add().await;
    let (away, dan, group, _) = away_group(&h).await;
    let request = InviteCreateRequest {
        max_uses: Some(1),
        ..InviteCreateRequest::default()
    };
    let link = invite_link(&dan, &away, &group, request).await;
    let path = format!("/api/groups/{}", group.as_str());
    away.faults().fail_reads_ending(Some(&path));

    // The only use is spent: the join must not be lost to the failed read.
    let joined = h.social.redeem_invite(&h.account(), &link).await;
    let uri = group_uri(&away, &group);
    assert_eq!(joined.expect("joined").group, uri);
    assert_eq!(found(&h, &uri), Some(GroupFound::Member));

    away.faults().fail_reads_ending(None);
    h.social.sync(&h.account()).await.expect("sync");
    assert_eq!(pointers(&h).await, std::slice::from_ref(&uri));
    let kept = h.social.store().social_group(&h.account(), &uri).unwrap();
    assert_eq!(kept.unwrap().group["name"], "Away", "read at last");
}

#[tokio::test]
async fn a_provider_keeping_membership_to_itself_is_asked_its_member_list() {
    let h = home().await;
    h.add().await;
    let (away, dan, group, _) = away_group(&h).await;
    away.configure_group(&group, |g| g.tier = Tier::Public);
    let link = invite_link(&dan, &away, &group, InviteCreateRequest::default()).await;
    h.social.redeem_invite(&h.account(), &link).await.unwrap();
    let uri = group_uri(&away, &group);
    drop_pointer(&h, &uri).await;
    away.faults().omit_membership(true);

    h.social.sync(&h.account()).await.expect("sync");
    assert_eq!(
        pointers(&h).await,
        std::slice::from_ref(&uri),
        "still a member"
    );
    assert_eq!(found(&h, &uri), Some(GroupFound::Member));

    // Out of the member list, out of the group.
    leave_elsewhere(&h, &away, &group).await;
    h.social.sync(&h.account()).await.expect("sync");
    assert_eq!(found(&h, &uri), None);
}

#[tokio::test]
async fn a_group_whose_provider_refuses_the_signature_is_left_as_kept() {
    let h = home().await;
    h.add().await;
    let (away, dan, group, _) = away_group(&h).await;
    let link = invite_link(&dan, &away, &group, InviteCreateRequest::default()).await;
    h.social.redeem_invite(&h.account(), &link).await.unwrap();
    let uri = group_uri(&away, &group);
    drop_pointer(&h, &uri).await;

    away.faults().refuse_signatures(true);
    h.social.sync(&h.account()).await.expect("sync");
    assert_eq!(found(&h, &uri), Some(GroupFound::Member), "spared");
    away.faults().refuse_signatures(false);
    h.social.sync(&h.account()).await.expect("sync");
    assert_eq!(pointers(&h).await, std::slice::from_ref(&uri));
}

#[tokio::test]
async fn a_request_outlives_its_group_closing_to_outsiders() {
    let h = home().await;
    h.add().await;
    let (bob, group, _) = bobs_group(&h, JoinPolicy::Request).await;
    let uri = group_uri(&h.provider, &group);
    let answer = h.social.join_group(&h.account(), &uri, None).await.unwrap();
    assert!(matches!(answer, JoinAnswer::Asked { .. }), "{answer:?}");

    // Now only members may read it (403), but the request is kept (§5.7).
    h.provider.configure_group(&group, |g| g.tier = Tier::Group);
    h.social.sync(&h.account()).await.unwrap();
    assert_eq!(found(&h, &uri), Some(GroupFound::Asked));

    let request = h.provider.join_requests(&group)[0].id.clone();
    bob.approve_join_request(&group, &request).await.unwrap();
    h.social.sync(&h.account()).await.unwrap();
    assert_eq!(found(&h, &uri), Some(GroupFound::Member));

    // A group that is gone (404) takes its request with it.
    let other = h.provider.create_group(&h.provider.actor("bob"), "Other");
    h.provider.configure_group(&other, |g| {
        g.tier = Tier::Public;
        g.join_policy = JoinPolicy::Request;
    });
    let other_uri = group_uri(&h.provider, &other);
    h.social
        .join_group(&h.account(), &other_uri, None)
        .await
        .unwrap();
    h.provider.remove_group(&other);
    h.social.sync(&h.account()).await.unwrap();
    assert_eq!(found(&h, &other_uri), None);
}

#[tokio::test]
async fn a_followed_channel_spared_spares_its_group() {
    use postrinch_ofscp::ofscp_core::wire::FollowCreateRequest;
    use postrinch_ofscp::ofscp_core::{ObjectRef, ObjectUri};

    let h = home().await;
    let (away, _, group, channel) = away_group(&h).await;
    away.configure_group(&group, |g| g.tier = Tier::Public);
    away.configure_channel(&channel, |c| c.tier = Tier::Public);
    let place = channel_uri(&away, &group, &channel);
    h.phone
        .follow(&FollowCreateRequest {
            channel: ObjectRef::Uri(ObjectUri::canonicalize(&place).unwrap()),
            group_id: None,
        })
        .await
        .expect("the follow");
    h.add().await;
    let uri = group_uri(&away, &group);
    assert_eq!(found(&h, &uri), Some(GroupFound::Followed));

    away.faults().refuse_signatures(true);
    h.social.sync(&h.account()).await.expect("sync");
    assert_eq!(found(&h, &uri), Some(GroupFound::Followed), "spared");
    let kept = h.social.store().social_place(&h.account(), &place).unwrap();
    assert!(kept.is_some(), "its channel too");
}

/// Members of `group` from elsewhere, one for each of `numbers`.
fn crowd(provider: &FakeProvider, group: &LocalId, numbers: std::ops::Range<u32>) {
    for n in numbers {
        let actor = Actor::canonicalize(&format!("member{n}@members.example")).unwrap();
        provider.add_member(group, &actor, "member");
    }
}

/// The member-list reads `provider` was sent for `group`, by query.
fn member_reads(provider: &FakeProvider, group: &LocalId) -> Vec<Option<String>> {
    let path = format!("/api/groups/{}/members", group.as_str());
    let requests = provider.requests().into_iter();
    requests
        .filter(|r| r.method == "GET" && r.path == path)
        .map(|r| r.query)
        .collect()
}

#[tokio::test]
async fn a_request_reads_one_page_of_members_a_sync() {
    let h = home().await;
    h.add().await;
    let (away, dan, group, _) = away_group(&h).await;
    away.configure_group(&group, |g| {
        g.tier = Tier::Public;
        g.join_policy = JoinPolicy::Request;
    });
    // Three pages of them, with Dan.
    crowd(&away, &group, 0..120);
    away.faults().omit_membership(true);
    let uri = group_uri(&away, &group);
    h.social.join_group(&h.account(), &uri, None).await.unwrap();
    let request = away.join_requests(&group)[0].id.clone();

    // Reading the list fails once on the way: the next sync goes on from
    // there. A new engine on the same store, as after a restart, does too.
    let path = format!("/api/groups/{}/members", group.as_str());
    for (read, from_start) in [(1, true), (2, false), (3, false), (4, false), (5, true)] {
        if read == 4 {
            // The newest member, on the page read first: the next lap
            // comes to her.
            away.faults().set_clock_offset(5);
            dan.approve_join_request(&group, &request).await.unwrap();
        }
        assert_eq!(found(&h, &uri), Some(GroupFound::Asked), "read {read}");
        away.faults()
            .fail_reads_ending((read == 2).then_some(&*path));
        let again = h.social_with_keys(h.keys.clone());
        let synced = again.sync(&h.account()).await;
        assert_eq!(synced.is_err(), read == 2, "{synced:?}");
        let reads = member_reads(&away, &group);
        assert_eq!(reads.len(), read, "one page a sync");
        let query = reads[read - 1].as_deref().unwrap_or_default();
        assert_eq!(!query.contains("cursor"), from_start, "{reads:?}");
        if read == 3 {
            assert_eq!(reads[1], reads[2], "where it left off");
        }
    }
    assert_eq!(found(&h, &uri), Some(GroupFound::Member));
}

#[tokio::test]
async fn a_member_list_cursor_refused_starts_the_list_over() {
    let h = home().await;
    h.add().await;
    let (away, _, group, _) = away_group(&h).await;
    away.configure_group(&group, |g| {
        g.tier = Tier::Public;
        g.join_policy = JoinPolicy::Request;
    });
    away.faults().omit_membership(true);
    let uri = group_uri(&away, &group);
    h.social.join_group(&h.account(), &uri, None).await.unwrap();
    let store = h.social.store();
    let mut kept = store.social_group(&h.account(), &uri).unwrap().unwrap();
    kept.asked_page = Some("not-a-cursor-of-it".to_owned());
    store.put_social_group(&kept).unwrap();

    h.social
        .sync(&h.account())
        .await
        .expect("synced all the same");
    let kept = store.social_group(&h.account(), &uri).unwrap().unwrap();
    assert_eq!((kept.found, kept.asked_page), (GroupFound::Asked, None));
    h.social.sync(&h.account()).await.unwrap();
    let reads = member_reads(&away, &group);
    assert!(reads[0].as_deref().unwrap().contains("cursor"), "{reads:?}");
    assert!(!reads[1].as_deref().unwrap_or_default().contains("cursor"));
}

#[tokio::test]
async fn a_request_to_a_group_at_home_reads_no_members() {
    let h = home().await;
    h.add().await;
    let (bob, group, _) = bobs_group(&h, JoinPolicy::Request).await;
    h.provider.faults().omit_membership(true);
    let uri = group_uri(&h.provider, &group);
    h.social.join_group(&h.account(), &uri, None).await.unwrap();
    h.social.sync(&h.account()).await.unwrap();
    assert_eq!(found(&h, &uri), Some(GroupFound::Asked));
    assert_eq!(member_reads(&h.provider, &group), []);

    let request = h.provider.join_requests(&group)[0].id.clone();
    bob.approve_join_request(&group, &request).await.unwrap();
    h.social.sync(&h.account()).await.unwrap();
    assert_eq!(found(&h, &uri), Some(GroupFound::Member));
}

#[tokio::test]
async fn being_let_into_a_group_for_members_only_is_found_at_once() {
    let h = home().await;
    h.add().await;
    let (away, dan, group, _) = away_group(&h).await;
    away.configure_group(&group, |g| {
        g.tier = Tier::Group;
        g.join_policy = JoinPolicy::Request;
    });
    crowd(&away, &group, 0..120);
    away.faults().omit_membership(true);
    let uri = group_uri(&away, &group);
    h.social.join_group(&h.account(), &uri, None).await.unwrap();
    h.social.sync(&h.account()).await.unwrap();
    assert_eq!(member_reads(&away, &group), [], "closed to her");

    let request = away.join_requests(&group)[0].id.clone();
    dan.approve_join_request(&group, &request).await.unwrap();
    away.faults().set_clock_offset(5);
    // Newer members put her off the first page.
    crowd(&away, &group, 120..180);
    h.social.sync(&h.account()).await.unwrap();
    assert_eq!(found(&h, &uri), Some(GroupFound::Member));
}
