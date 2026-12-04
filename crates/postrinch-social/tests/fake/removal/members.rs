//! What a group's member list says of the person (§5.7), and what it
//! does not.

use postrinch_ofscp::ofscp_core::wire::{JoinPolicy, Tier};
use postrinch_social::LiveOptions;

use super::{Away, UNCLEAR};
use std::time::Duration;

use crate::common::{in_time, requests_to};

#[tokio::test]
async fn a_member_list_out_of_reach_is_no_removal() {
    let a = Away::new().await;
    a.known().await;
    a.away.faults().omit_membership(true);
    for (status, code) in UNCLEAR
        .into_iter()
        .chain([(403, Some("forbidden")), (404, Some("not_found"))])
    {
        a.unpoint().await;
        let path = a.path("/members");
        a.away.faults().answer_ending(&path, status, code);
        a.sync().await;
        a.assert_here(&format!("{status} {code:?}"));
    }
}

#[tokio::test]
async fn the_whole_member_list_without_the_person_is_a_removal() {
    let a = Away::new().await;
    a.away.configure_group(&a.group, |g| {
        g.tier = Tier::Public;
        g.join_policy = JoinPolicy::Open;
    });
    a.away.faults().omit_membership(true);
    a.unpoint().await;
    a.sync().await;
    a.assert_kept("in the list").await;

    a.leave_elsewhere().await;
    a.sync().await;
    a.assert_forgotten().await;
}

#[tokio::test]
async fn a_member_list_without_an_end_is_no_removal() {
    // The cursor it was asked with given back, cursors going round, and
    // pages that go on past the most a walk follows: the sync ends, and
    // the group is kept.
    for cursors in [1, 3, usize::MAX] {
        let a = Away::new().await;
        a.away.faults().omit_membership(true);
        a.away.faults().endless_members(Some(cursors));
        a.unpoint().await;
        let few = LiveOptions {
            walk_pages: 5,
            ..LiveOptions::default()
        };
        let social = a.h.social.clone().with_live_options(few);
        in_time(social.sync(&a.h.account())).await.expect("syncs");
        a.assert_here(&format!("{cursors} cursors"));
    }
}

/// Ada's group elsewhere, home's pointer to it gone, whose member list
/// leaves out the person's membership and has no end.
async fn endless_list() -> Away {
    let a = Away::new().await;
    a.away.faults().omit_membership(true);
    a.away.faults().endless_members(Some(usize::MAX));
    a.unpoint().await;
    a
}

/// The member list's pages asked for so far.
fn member_pages(a: &Away) -> usize {
    requests_to(&a.away, &a.path("/members")).len()
}

#[tokio::test]
async fn a_member_walk_stops_when_its_time_is_up() {
    let a = endless_list().await;
    let no_time = LiveOptions {
        member_walk_time: Duration::ZERO,
        ..LiveOptions::default()
    };
    let social = a.h.social.clone().with_live_options(no_time);
    in_time(social.sync(&a.h.account())).await.expect("syncs");
    a.assert_here("out of time");
    assert_eq!(member_pages(&a), 1, "no page followed past the time");
}

#[tokio::test]
async fn a_member_walk_that_failed_is_not_walked_again_for_a_while() {
    let a = endless_list().await;
    let options = |backoff| LiveOptions {
        walk_pages: 5,
        walk_backoff: backoff,
        ..LiveOptions::default()
    };
    let hours =
        a.h.social
            .clone()
            .with_live_options(options(Duration::from_secs(3600)));
    in_time(hours.sync(&a.h.account())).await.expect("syncs");
    let walked = member_pages(&a);
    assert!(walked > 1, "walked: {walked}");
    in_time(hours.sync(&a.h.account())).await.expect("syncs");
    a.assert_here("backed off");
    assert_eq!(member_pages(&a), walked, "not walked again");

    // Backed off long enough, it is walked again.
    let now =
        a.h.social
            .clone()
            .with_live_options(options(Duration::ZERO));
    in_time(now.sync(&a.h.account())).await.expect("syncs");
    assert!(member_pages(&a) > walked);
}

#[tokio::test]
async fn every_way_a_walk_fails_is_backed_off() {
    // The cursor it was asked with given back, and cursors going round.
    for cursors in [1, 3] {
        let a = Away::new().await;
        a.away.faults().omit_membership(true);
        a.away.faults().endless_members(Some(cursors));
        a.unpoint().await;
        let few = LiveOptions {
            walk_pages: 5,
            ..LiveOptions::default()
        };
        let social = a.h.social.clone().with_live_options(few);
        in_time(social.sync(&a.h.account())).await.expect("syncs");
        let walked = member_pages(&a);
        in_time(social.sync(&a.h.account())).await.expect("syncs");
        a.assert_here(&format!("{cursors} cursors"));
        assert_eq!(
            member_pages(&a),
            walked,
            "{cursors} cursors: not walked again"
        );
    }
}
