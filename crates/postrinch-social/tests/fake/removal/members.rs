//! What a group's member list says of the person (§5.7), and what it
//! does not.

use postrinch_ofscp::ofscp_core::wire::{JoinPolicy, Tier};
use postrinch_social::LiveOptions;

use super::{Away, UNCLEAR};
use crate::common::in_time;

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
