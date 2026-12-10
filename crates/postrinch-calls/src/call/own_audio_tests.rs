//! The rules of one's own audio, with names for microphones.

use postrinch_social::SelfChange;

use super::{Opened, OwnAudio, Told};
use crate::call::MicrophoneState;
use crate::call::MuteDeafen;

type Audio = OwnAudio<&'static str>;

/// Joined muted with no microphone, as the window joins when none opened
/// in time.
fn joined_without() -> Audio {
    OwnAudio::new(MuteDeafen::new(true, false, true), None)
}

fn told(muted: bool, deafened: bool) -> Told {
    Told { muted, deafened }
}

/// Case 1: unmuted with no microphone, the host still hears muted; once
/// one opens, unmuted.
#[test]
fn unmuting_with_no_microphone_tells_the_host_only_once_one_opens() {
    let mut a = joined_without();
    a.set_muted(false);
    assert!(!a.muted(), "the person's ask shows");
    assert_eq!(a.told(), told(true, false), "nobody is told unmuted");
    assert!(!a.sending());
    let t = a.ask();
    assert_eq!(a.microphone(), MicrophoneState::Opening);
    assert_eq!(a.told(), told(true, false));
    assert_eq!(a.opened::<()>(t, Ok("default")), Opened::Used(None));
    assert_eq!(a.microphone(), MicrophoneState::Open);
    assert_eq!(a.told(), told(false, false));
    assert!(a.sending());
}

/// Case 2: Deafen pressed while the microphone opens to unmute holds:
/// the open puts the microphone in use, and it sends nothing.
#[test]
fn deafening_while_the_microphone_opens_holds_when_it_opens() {
    let mut a = joined_without();
    a.set_muted(false);
    let t = a.ask();
    a.set_deafened(true);
    assert_eq!(a.opened::<()>(t, Ok("default")), Opened::Used(None));
    assert!(a.deafened() && a.muted());
    assert_eq!(a.told(), told(true, true));
    assert!(!a.sending());
    // Undeafening goes back to unmuted, as one was before deafening.
    a.set_deafened(false);
    assert!(!a.muted());
    assert!(a.sending());
}

/// Case 2, by Mute: muting while it opens stays muted.
#[test]
fn muting_while_the_microphone_opens_holds_when_it_opens() {
    let mut a = joined_without();
    a.set_muted(false);
    let t = a.ask();
    a.set_muted(true);
    assert_eq!(a.opened::<()>(t, Ok("default")), Opened::Used(None));
    assert!(a.muted());
    assert_eq!(a.told(), told(true, false));
    assert!(!a.sending());
}

/// Case 3: an earlier microphone that finishes opening last is let go;
/// the one chosen last stays.
#[test]
fn a_microphone_asked_for_before_the_last_is_never_used() {
    let mut a = joined_without();
    a.set_muted(false);
    let first = a.ask();
    let second = a.ask();
    assert_eq!(a.opened::<()>(second, Ok("b")), Opened::Used(None));
    assert_eq!(
        a.opened::<()>(first, Ok("a")),
        Opened::Superseded(Some("a"))
    );
    assert_eq!(a.mic(), Some(&"b"));
    // And the other way round: the earlier one finishing first is not
    // used while the later is on its way.
    let mut a = joined_without();
    let first = a.ask();
    let second = a.ask();
    assert_eq!(
        a.opened::<()>(first, Ok("a")),
        Opened::Superseded(Some("a"))
    );
    assert_eq!(a.mic(), None);
    assert_eq!(a.microphone(), MicrophoneState::Opening);
    assert_eq!(a.opened::<()>(second, Ok("b")), Opened::Used(None));
    assert_eq!(a.mic(), Some(&"b"));
}

/// A microphone given open at once supersedes one still opening.
#[test]
fn a_microphone_used_at_once_supersedes_one_opening() {
    let mut a = joined_without();
    let t = a.ask();
    assert_eq!(a.use_now("b"), None);
    assert_eq!(a.use_now("c"), Some("b"), "the one replaced is handed back");
    assert_eq!(a.use_now("b"), Some("c"));
    assert_eq!(a.opened::<()>(t, Ok("a")), Opened::Superseded(Some("a")));
    assert_eq!(a.mic(), Some(&"b"));
}

/// Case 4: a second open of the same choice supersedes the first; only
/// the last is used, once.
#[test]
fn asking_twice_uses_the_last_open_only() {
    let mut a = joined_without();
    a.set_muted(false);
    let first = a.ask();
    let second = a.ask();
    assert_eq!(
        a.opened::<()>(first, Ok("a1")),
        Opened::Superseded(Some("a1"))
    );
    assert_eq!(a.opened::<()>(second, Ok("a2")), Opened::Used(None));
    assert_eq!(
        a.opened::<()>(second, Ok("a3")),
        Opened::Superseded(Some("a3"))
    );
    assert_eq!(a.mic(), Some(&"a2"));
}

/// Case 4: after the call ends nothing opening is put in use.
#[test]
fn an_open_finishing_after_the_end_is_let_go() {
    let mut a = joined_without();
    let t = a.ask();
    assert_eq!(a.end(), None);
    assert_eq!(a.opened::<()>(t, Ok("a")), Opened::Superseded(Some("a")));
    assert_eq!(a.mic(), None);
}

/// With no microphone to fall back on, a failed open mutes again; with
/// one, the person's ask stands.
#[test]
fn a_failed_open_mutes_only_with_no_microphone() {
    let mut a = joined_without();
    a.set_muted(false);
    let t = a.ask();
    assert_eq!(a.opened(t, Err("refused")), Opened::Failed("refused"));
    assert!(a.muted());
    assert_eq!(a.microphone(), MicrophoneState::Missing);

    let mut a: Audio = OwnAudio::new(MuteDeafen::new(false, false, false), Some("a"));
    let t = a.ask();
    assert_eq!(a.opened(t, Err("missing")), Opened::Failed("missing"));
    assert!(!a.muted());
    assert_eq!(a.mic(), Some(&"a"));
    assert!(a.sending());
}

/// A failed open while deafened leaves one muted after undeafening too.
#[test]
fn a_failed_open_while_deafened_stays_muted_after() {
    let mut a = joined_without();
    a.set_muted(false);
    let t = a.ask();
    a.set_deafened(true);
    assert_eq!(a.opened(t, Err("refused")), Opened::Failed("refused"));
    a.set_deafened(false);
    assert!(a.muted());
}

/// Unmuting while deafened undeafens: the person asked to be heard.
#[test]
fn unmuting_while_deafened_undeafens() {
    let mut a: Audio = OwnAudio::new(MuteDeafen::new(false, false, false), Some("a"));
    a.set_deafened(true);
    a.set_muted(false);
    assert!(!a.deafened() && !a.muted());
    assert!(a.sending());
}

/// What the host is sent: deafening says muted with it; undeafening
/// carries the unmute in the same command.
#[test]
fn the_change_sent_follows_section_9_5() {
    let deafen = told(false, false).change_to(told(true, true));
    assert_eq!(
        deafen,
        SelfChange {
            muted: Some(true),
            deafened: Some(true),
            ..SelfChange::default()
        }
    );
    // Deafening from muted still says muted.
    let deafen = told(true, false).change_to(told(true, true));
    assert_eq!(deafen.muted, Some(true));
    let back = told(true, true).change_to(told(false, false));
    assert_eq!(
        back,
        SelfChange {
            muted: Some(false),
            deafened: Some(false),
            ..SelfChange::default()
        }
    );
    let back_muted = told(true, true).change_to(told(true, false));
    assert_eq!(back_muted.muted, None, "muted unchanged at the host");
    assert_eq!(
        told(true, false).change_to(told(true, false)),
        SelfChange::default()
    );
}

/// The microphone in use under `ticket` is the one named.
fn in_use(a: &Audio) -> Option<(super::Ticket, &'static str)> {
    a.in_use().map(|(t, mic)| (t, *mic))
}

/// Unplugged while unmuted: let go, muted, and the host is told muted.
#[test]
fn a_microphone_lost_while_unmuted_mutes() {
    let mut a = OwnAudio::new(MuteDeafen::new(false, false, false), Some("usb"));
    assert_eq!(a.told(), told(false, false));
    let (ticket, _) = in_use(&a).expect("joined with one");
    assert_eq!(a.lost(ticket), Some("usb"), "handed back to be let go");
    assert_eq!(a.microphone(), MicrophoneState::Missing);
    assert!(a.muted(), "not left looking heard");
    assert_eq!(a.told(), told(true, false), "the host hears muted");
    assert!(!a.sending());
    assert_eq!(a.lost(ticket), None, "lost once");
}

/// One that went away after another replaced it changes nothing, whether
/// the other was switched to or opened.
#[test]
fn a_microphone_lost_after_it_was_replaced_changes_nothing() {
    let mut a = OwnAudio::new(MuteDeafen::new(false, false, false), Some("usb"));
    let (first, _) = in_use(&a).unwrap();
    a.use_now("desk");
    let (switched, _) = in_use(&a).unwrap();
    assert_ne!(first, switched);
    assert_eq!(a.lost(first), None);
    let t = a.ask();
    assert_eq!(a.opened::<()>(t, Ok("headset")), Opened::Used(Some("desk")));
    assert_eq!(a.lost(switched), None);
    assert_eq!(in_use(&a).map(|(_, m)| m), Some("headset"));
    assert!(!a.muted() && a.sending());
    assert_eq!(a.told(), told(false, false));
}

/// Lost while another opens: muted now; the open goes on, and once it
/// finishes one stays muted, as with no microphone one asked for nothing.
#[test]
fn a_microphone_lost_while_another_opens_leaves_the_open_going() {
    let mut a = OwnAudio::new(MuteDeafen::new(false, false, false), Some("usb"));
    let (ticket, _) = in_use(&a).unwrap();
    let t = a.ask();
    assert_eq!(a.lost(ticket), Some("usb"));
    assert_eq!(a.microphone(), MicrophoneState::Opening);
    assert_eq!(a.opened::<()>(t, Ok("desk")), Opened::Used(None));
    assert!(a.muted());
    assert_eq!(a.told(), told(true, false));
}

/// Lost while deafened: undeafening leaves one muted.
#[test]
fn a_microphone_lost_while_deafened_stays_muted_after() {
    let mut a = OwnAudio::new(MuteDeafen::new(false, false, false), Some("usb"));
    let (ticket, _) = in_use(&a).unwrap();
    a.set_deafened(true);
    a.lost(ticket);
    a.set_deafened(false);
    assert!(a.muted());
    assert_eq!(a.told(), told(true, false));
}
