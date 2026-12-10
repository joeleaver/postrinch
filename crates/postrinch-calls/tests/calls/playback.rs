//! What plays (§9.5 *Enforcement*): nothing while one is deafened, and
//! nothing from a participant a moderator muted, even one whose own
//! client goes on sending, as `mesh` asks of each client.

use postrinch_ofscp_fake::CallHosting;
use postrinch_social::{JoinOptions, Moderation};

use crate::harness::{init, mic, until};
use crate::room::{all_hear, join, room};
use crate::sound::Played;

#[test]
fn deafened_nothing_plays_and_undeafened_it_plays_again() {
    let main = init();
    let played = Played::capture();
    let r = room(&main, CallHosting::mesh(), &["ada", "bob"]);
    let ada = join(&main, &r, 0, Some(mic(0)), None, JoinOptions::default());
    let bob = join(&main, &r, 1, Some(mic(1)), None, JoinOptions::default());
    all_hear(&[&ada, &bob]);
    played.until_heard("the two to play each other");

    // Deafened, Ada is muted too: Bob plays her silence, and she must
    // play nothing of his voice.
    ada.media.set_deafened(true);
    played.until_silent("Ada to play nothing, deafened", || {});

    ada.media.set_deafened(false);
    played.until_heard("Ada to play Bob again, and Bob her");
}

#[test]
fn a_server_muted_peer_is_not_played_even_if_it_sends() {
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

    // Ada mutes herself, so all that plays is Bob's voice at hers.
    ada.media.set_muted(true);
    until("Bob to see Ada muted", || {
        bob.sees(&ada).is_some_and(|p| p.muted && !p.speaking)
    });
    played.until_heard("Ada to play Bob");

    // Ada, who owns the group, mutes Bob for everyone. His client stops
    // his microphone; this one, misbehaving, keeps it on. Ada's client
    // plays none of it all the same.
    let (moderator, place, user) = (&r.people[0], &r.voice, &r.people[1]);
    let mute = r
        .social
        .moderate_call(moderator, place, user, Moderation::ServerMute(true));
    main.run(mute).expect("Ada mutes Bob");
    until("Ada to see Bob server-muted", || {
        ada.sees(&bob).is_some_and(|p| p.server_muted)
    });
    played.until_silent("Ada to play nothing of Bob's", || bob_mic.set_on(true));

    let unmute = r
        .social
        .moderate_call(moderator, place, user, Moderation::ServerMute(false));
    main.run(unmute).expect("Ada unmutes Bob");
    played.until_heard("Ada to play Bob again");
}
