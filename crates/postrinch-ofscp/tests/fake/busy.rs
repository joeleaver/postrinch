//! A group change answered `429 too_many_requests` with `Retry-After: 1`,
//! as when the caller already has its share of joins, redemptions or
//! other group changes in flight: it is tried again after the wait, each
//! time signed afresh, and only so often.

use std::collections::HashSet;
use std::time::{Duration, Instant};

use ofscp_core::wire::{ErrorCode, InviteCreateRequest, JoinCreate, Tier};
use postrinch_ofscp::Error;
use postrinch_ofscp::http::JoinOutcome;
use postrinch_ofscp_fake::{Authentication, RecordedRequest};

use crate::common::{requests_to, signed_in, transport, world};

/// The statuses of `tries`, and whether each was verified with a nonce of
/// its own: a retry that reused a signature would be refused as a replay.
fn statuses_signed_afresh(tries: &[RecordedRequest]) -> Vec<u16> {
    let nonces: HashSet<_> = tries.iter().map(|r| r.nonce.clone().unwrap()).collect();
    assert_eq!(nonces.len(), tries.len(), "a fresh nonce each time (§4.5)");
    for tried in tries {
        assert!(
            matches!(tried.authentication, Authentication::Verified { .. }),
            "{:?}",
            tried.authentication
        );
    }
    tries.iter().map(|r| r.status).collect()
}

#[tokio::test]
async fn a_busy_join_is_tried_again_after_the_wait() {
    let w = world().await;
    w.provider
        .configure_group(&w.group, |g| g.tier = Tier::Public);
    let bob = signed_in(&transport(), &w.provider, "bob").await;
    w.provider.faults().busy_group_changes(2);
    let started = Instant::now();
    let joined = bob.join(&w.group, &JoinCreate::default()).await;
    assert!(matches!(joined, Ok(JoinOutcome::Joined(_))), "{joined:?}");
    assert!(
        started.elapsed() >= Duration::from_secs(2),
        "Retry-After: 1, twice"
    );
    let path = format!("/api/groups/{}/join", w.group.as_str());
    let tries = requests_to(&w.provider, &path);
    assert_eq!(statuses_signed_afresh(&tries), [429, 429, 201]);
}

#[tokio::test]
async fn a_busy_redemption_is_tried_again_after_the_wait() {
    let w = world().await;
    let invite = w
        .alice
        .create_invite(&w.group, &InviteCreateRequest::default())
        .await
        .expect("an invite");
    let bob = signed_in(&transport(), &w.provider, "bob").await;
    w.provider.faults().busy_group_changes(1);
    let redeemed = bob.redeem_invite(&invite.token).await.expect("redeemed");
    assert_eq!(redeemed.group_id, w.group);
    let path = format!("/api/invites/{}/redeem", invite.token);
    let tries = requests_to(&w.provider, &path);
    assert_eq!(statuses_signed_afresh(&tries), [429, 200]);
}

#[tokio::test]
async fn a_join_still_busy_after_the_retries_comes_back_as_the_problem() {
    let w = world().await;
    w.provider
        .configure_group(&w.group, |g| g.tier = Tier::Public);
    let bob = signed_in(&transport(), &w.provider, "bob").await;
    w.provider.faults().busy_group_changes(10);
    let Err(Error::Problem(problem)) = bob.join(&w.group, &JoinCreate::default()).await else {
        panic!("the 429 comes back");
    };
    assert_eq!(problem.status, 429);
    assert_eq!(problem.error_code, Some(ErrorCode::TooManyRequests));
    assert_eq!(problem.retry_after, Some(Duration::from_secs(1)));
    // The first attempt and three retries.
    let path = format!("/api/groups/{}/join", w.group.as_str());
    assert_eq!(
        statuses_signed_afresh(&requests_to(&w.provider, &path)),
        [429; 4]
    );
}
