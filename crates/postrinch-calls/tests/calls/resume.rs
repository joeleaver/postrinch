//! Coming back after a dropped socket (§9.3): the media is kept while the
//! line is down, and led back to one connection per pair after; and what
//! one changed of one's own state meanwhile holds, and reaches the host.

use std::time::Duration;

use postrinch_calls::Line;
use postrinch_ofscp_fake::CallHosting;
use postrinch_social::JoinOptions;

use crate::harness::{init, mic, pump_for, until};
use crate::relayed::{Relayed, ice_ufrag, sess_id};
use crate::room::{Client, Room, all_hear, join, room};
use crate::sound::Played;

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
    drop_line(&r, &bob);
    pump_for(Duration::from_millis(500));
    assert!(ada.hears(&bob) && cy.hears(&bob) && bob.hears(&ada));

    // He resumes, and leads each of his pairs back to one connection
    // (§9.3) while Ada and Cy follow.
    bring_back(&r, &bob);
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

#[test]
fn a_negotiation_lost_while_a_peer_was_down_is_led_back_after() {
    let main = init();
    let r = room(&main, CallHosting::mesh(), &["ada", "bob"]);
    let mut relayed = Relayed::new(r.provider.mesh_signals());
    // Bob joins first, so Ada, the later joiner, is the impolite side of
    // their pair (§9.4). She only listens at first.
    let bob = join(&main, &r, 1, Some(mic(1)), None, JoinOptions::default());
    let ada = join(&main, &r, 0, None, None, JoinOptions::default());
    until("Ada to hear Bob", || ada.hears(&bob));

    drop_line(&r, &bob);
    let (ada_s, bob_s) = (ada.handle.session(), bob.handle.session());
    let before = relayed.last_description(&bob_s, &ada_s);
    let dropped = relayed.len();

    // Ada starts talking meanwhile. Her offer of the microphone is for
    // Bob, who is suspended: the host drops it, and her offer stays out.
    ada.media.switch_microphone(mic(0));
    until("Ada's offer to be sent, and lost", || {
        relayed.offers_since(dropped, &ada_s, &bob_s) > 0
    });

    // Bob resumes and leads: Ada must give up her lost offer and follow
    // (impolite, she would ignore his), and he must offer.
    bring_back(&r, &bob);
    all_hear(&[&ada, &bob]);

    // He led on a restarted connection or a new one.
    let led = relayed
        .first_offer_since(dropped, &bob_s, &ada_s)
        .expect("Bob offers after his resume");
    let before = before.expect("Bob's description before the drop");
    assert!(
        sess_id(&led) != sess_id(&before) || ice_ufrag(&led) != ice_ufrag(&before),
        "Bob's offer after his resume neither restarts ICE nor comes from a new connection"
    );
}

#[test]
fn a_mute_and_a_deafen_while_the_line_is_down_hold_and_reach_the_host_after() {
    let main = init();
    let played = Played::capture();
    let r = room(&main, CallHosting::mesh(), &["ada", "bob"]);
    let ada = join(&main, &r, 0, Some(mic(0)), None, JoinOptions::default());
    let bob_mic = mic(1);
    let bob = join(
        &main,
        &r,
        1,
        Some(bob_mic.clone()),
        None,
        JoinOptions::default(),
    );
    all_hear(&[&ada, &bob]);
    played.until_heard("the two to play each other");

    // Bob's line drops, his media goes on, and he mutes: the host can't
    // be told, and his microphone stays off all the same.
    drop_line(&r, &bob);
    bob.media.set_muted(true);
    until("Ada to hear Bob no more", || {
        ada.sees(&bob).is_some_and(|p| !p.speaking)
    });
    pump_for(Duration::from_secs(1));
    assert!(bob.view().me.muted && !bob_mic.is_on(), "Bob's mute held");

    // He deafens too: Ada's voice no longer plays at his end (and she
    // plays his silence).
    bob.media.set_deafened(true);
    played.until_silent("Bob to play nothing, deafened", || {});
    played.stays_silent("Bob, deafened while down", Duration::from_secs(1));
    let me = bob.view().me;
    assert!(
        me.deafened && me.muted && !bob_mic.is_on(),
        "Bob's deafen held"
    );

    // Back, his client tells the host what it missed.
    bring_back(&r, &bob);
    let bob_s = bob.handle.session();
    until("the host to hold Bob muted and deafened", || {
        let call = ada.handle.call();
        let held = call.participants.iter().find(|p| p.session == bob_s);
        held.is_some_and(|p| p.muted && p.deafened)
    });
    assert!(!bob_mic.is_on());
    played.stays_silent("Bob, deafened after", Duration::from_secs(1));
}

/// `who`'s socket drops, and stays down until [`bring_back`].
fn drop_line(r: &Room, who: &Client) {
    r.provider.faults().refuse_ws_auth(true);
    assert!(
        r.provider
            .close_call_connection(&who.handle.session(), 1001)
    );
    until("the line to drop", || who.view().line == Line::Down);
}

/// `who`'s line comes back, resuming its participation.
fn bring_back(r: &Room, who: &Client) {
    r.provider.faults().refuse_ws_auth(false);
    until("the line to come back", || who.view().line == Line::Up);
}
