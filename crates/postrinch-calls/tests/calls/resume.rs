//! Coming back after a dropped socket (§9.3): the media is kept while the
//! line is down, and led back to one connection per pair after.

use postrinch_calls::Line;
use postrinch_ofscp_fake::CallHosting;
use postrinch_social::JoinOptions;

use std::time::Duration;

use crate::harness::{init, mic, pump_for, until};
use crate::room::{all_hear, join, room};

#[test]
fn a_resume_after_a_dropped_socket_keeps_the_call_s_sound() {
    let main = init();
    let r = room(&main, CallHosting::mesh(), &["ada", "bob", "cyd"]);
    let ada = join(&main, &r, 0, Some(mic(0)), None, JoinOptions::default());
    let bob = join(&main, &r, 1, Some(mic(1)), None, JoinOptions::default());
    let cy = join(&main, &r, 2, Some(mic(2)), None, JoinOptions::default());
    all_hear(&[&ada, &bob, &cy]);

    // Bob's socket drops (his network, say), and stays down a while: his
    // media is kept meanwhile, so the others still hear him.
    r.provider.faults().refuse_ws_auth(true);
    assert!(
        r.provider
            .close_call_connection(&bob.handle.session(), 1001)
    );
    until("Bob's line to drop", || bob.view().line == Line::Down);
    pump_for(Duration::from_millis(500));
    assert!(ada.hears(&bob) && cy.hears(&bob) && bob.hears(&ada));

    // He resumes, and leads each of his pairs back to one connection
    // (§9.3) while Ada and Cy follow.
    r.provider.faults().refuse_ws_auth(false);
    until("Bob's line to come back", || bob.view().line == Line::Up);
    all_hear(&[&ada, &bob, &cy]);

    // The pairs settled on working connections: a change still crosses
    // each of them.
    bob.media.set_muted(true);
    until("Ada and Cy to see Bob muted and silent", || {
        [&ada, &cy]
            .iter()
            .all(|c| c.sees(&bob).is_some_and(|p| p.muted && !p.speaking))
    });
}
