//! `mesh` (§9.4): a connection with each other participant.

use postrinch_calls::{Line, Link};
use postrinch_ofscp_fake::CallHosting;
use postrinch_social::JoinOptions;

use crate::harness::{init, mic, until};
use crate::relayed::Relayed;
use crate::room::{all_hear, join, room};

#[test]
fn three_people_hear_each_other_and_a_leave_closes_its_connection() {
    let main = init();
    let r = room(&main, CallHosting::mesh(), &["ada", "bob", "cyd"]);
    let ada = join(&main, &r, 0, Some(mic(0)), None, JoinOptions::default());
    let bob = join(&main, &r, 1, Some(mic(1)), None, JoinOptions::default());
    let cy = join(&main, &r, 2, Some(mic(2)), None, JoinOptions::default());
    all_hear(&[&ada, &bob, &cy]);

    drop(cy.media.leave());
    until("Ada and Bob to see Cy gone", || {
        ada.sees(&cy).is_none() && bob.sees(&cy).is_none()
    });
    assert!(matches!(cy.view().line, Line::Ended(_)));
    all_hear(&[&ada, &bob]);
}

#[test]
fn offers_crossing_in_a_renegotiation_settle_on_one_connection() {
    let main = init();
    let r = room(&main, CallHosting::mesh(), &["ada", "bob"]);
    let mut relayed = Relayed::new(r.provider.mesh_signals());
    // Each joins only listening, then both start talking at once: each
    // adds its microphone, and both offer the change together (§9.4
    // *Renegotiation*: Ada, the earlier joiner, is the polite one).
    let ada = join(&main, &r, 0, None, None, JoinOptions::default());
    let bob = join(&main, &r, 1, None, None, JoinOptions::default());
    until("Ada and Bob to connect", || {
        ada.sees(&bob).is_some_and(|p| p.link == Link::Connected)
            && bob.sees(&ada).is_some_and(|p| p.link == Link::Connected)
    });
    // The host holds what they send each other until both have offered:
    // neither has seen the other's offer when making its own, so they
    // cross.
    let (ada_s, bob_s) = (ada.handle.session(), bob.handle.session());
    let start = relayed.len();
    r.provider.hold_mesh_signals();
    let (ada_mic, bob_mic) = (mic(0), mic(1));
    assert!(!ada.media.has_microphone(), "joined listening only");
    ada.media.switch_microphone(ada_mic);
    assert!(ada.media.has_microphone());
    bob.media.switch_microphone(bob_mic);
    until("both offers to be made", || {
        relayed.offers_since(start, &ada_s, &bob_s) > 0
            && relayed.offers_since(start, &bob_s, &ada_s) > 0
    });
    r.provider.release_mesh_signals();
    all_hear(&[&ada, &bob]);
}
