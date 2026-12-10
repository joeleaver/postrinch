//! `sfu` (§9.4): one connection with the host's forwarding unit, here a
//! rinch-rtc peer standing in for it.

use postrinch_calls::Link;
use postrinch_ofscp_fake::CallHosting;
use postrinch_social::JoinOptions;

use crate::harness::{init, mic};
use crate::host::Host;
use crate::room::{join, join_bare, room};

#[test]
fn the_unit_answers_the_client_then_offers_it_another_s_voice() {
    let main = init();
    let r = room(&main, CallHosting::sfu(), &["ada", "bob"]);
    // Bob's media goes through the unit too; this test forwards a voice
    // for him.
    let (bob, _bob_news) = join_bare(&main, &r, 1);
    let inbox = r.provider.sfu_inbox();
    let ada = join(&main, &r, 0, Some(mic(0)), None, JoinOptions::default());
    let mut host = Host::new(
        &r.provider,
        inbox,
        ada.handle.call().id,
        ada.handle.session(),
    );

    // The client offers first (§9.4 *SFU*): the unit answers.
    host.serve_until("the unit to hear Ada", |h| h.hears_client());
    assert_eq!(ada.view().sfu, Some(Link::Connected));

    // The unit re-offers with Bob's voice, labelled his; Ada answers.
    let offer = host.forward_voice_of(&bob.session());
    host.send(offer);
    host.take_answer();
    let mut n = 0;
    host.serve_until("Ada to hear Bob through the unit", |_| {
        n += 1;

        ada.hears_session(&bob.session())
    });
}

#[test]
fn offers_crossing_with_the_unit_leave_the_client_answering() {
    let main = init();
    let r = room(&main, CallHosting::sfu(), &["ada", "bob"]);
    let (bob, _bob_news) = join_bare(&main, &r, 1);
    let inbox = r.provider.sfu_inbox();
    // Ada only listens at first: her offer has nothing to send.
    let ada = join(&main, &r, 0, None, None, JoinOptions::default());
    let mut host = Host::new(
        &r.provider,
        inbox,
        ada.handle.call().id,
        ada.handle.session(),
    );
    host.serve_until("Ada to connect to the unit", |_| {
        ada.view().sfu == Some(Link::Connected)
    });

    // Both offer at once: the unit Bob's voice, Ada her new microphone.
    // The unit holds its offer until Ada's has arrived, so they cross.
    let offer = host.forward_voice_of(&bob.session());
    ada.media.switch_microphone(mic(0));
    let _ignored = host.next_offer();
    host.send(offer);
    // Ada is polite: she rolls hers back and answers the unit's, then
    // offers her microphone again, which the unit answers.
    host.take_answer();
    host.serve_until("the unit and Ada to hear each other", |h| {
        h.hears_client() && ada.hears_session(&bob.session())
    });
}
