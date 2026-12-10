//! What the call screen says in words: the notices about one's own camera,
//! screen share and changes (`postrinch_calls::Notice`), and, back in the place, how a
//! call one was in ended (the calls mockup's "Call ended").

use jiff::Zoned;
use postrinch_calls::Notice;
use postrinch_ofscp::ofscp_core::ws::{CallEndReason, ParticipantLeftReason};
use postrinch_social::{CallEnd, NotBack};

/// A notice, as the stage's banner says it.
pub fn notice(notice: &Notice) -> String {
    match notice {
        Notice::VideoLimit => {
            "Your camera stays off: the call has as many cameras on as it allows.".into()
        }
        Notice::CameraStopped => {
            "Your camera was turned off: the call had no room for it when you came back.".into()
        }
        Notice::ScreenLimit => {
            "Your screen isn't shared: the call has as many cameras and screens on as it allows."
                .into()
        }
        Notice::ScreenStopped => {
            "Your screen stopped being shared: the call had no room for it when you came back."
                .into()
        }
        Notice::MicrophoneLost => {
            "Your microphone went away, so you're muted. Choose another with \u{25be}.".into()
        }
        Notice::NotSaved(why) => format!("That didn't change: {why}"),
        Notice::MediaFailed(why) => format!("Sound or video stopped on a connection: {why}"),
    }
}

/// What the place says once the call one was in ended for one at `now`,
/// if anything: when the call ended and how long it went, or why one is
/// out of it. Leaving, or going on to another call, says nothing: the
/// place shows the call as it is.
pub fn ended(end: &CallEnd, now: &Zoned) -> Option<String> {
    let at = now.strftime("%H:%M");
    let said = match end {
        CallEnd::Ended {
            reason: CallEndReason::Declined,
            ..
        } => "They declined the call.".to_owned(),
        CallEnd::Ended {
            reason: CallEndReason::Missed,
            ..
        } => "Nobody answered the call.".to_owned(),
        CallEnd::Ended {
            reason: CallEndReason::Cancelled,
            ..
        } => return None,
        CallEnd::Ended { duration, .. } => match duration.and_then(minutes) {
            Some(went) => format!("The call ended at {at}, after {went}"),
            None => format!("The call ended at {at}"),
        },
        CallEnd::Left { reason, .. } => match reason {
            ParticipantLeftReason::Left | ParticipantLeftReason::Switched => return None,
            ParticipantLeftReason::Removed => "You were taken out of the call.".to_owned(),
            ParticipantLeftReason::Access => {
                "You were taken out of the call: you can't see this place any more.".to_owned()
            }
            ParticipantLeftReason::Moved => "You were moved to another call.".to_owned(),
            ParticipantLeftReason::Ended => format!("The call ended at {at}"),
            ParticipantLeftReason::Disconnected => {
                "Your connection dropped, and the call went on without you.".to_owned()
            }
            ParticipantLeftReason::Other(_) => "You are no longer in the call.".to_owned(),
        },
        CallEnd::NotBack(NotBack::CallEnded) => {
            "The call ended while your connection was down.".to_owned()
        }
        CallEnd::NotBack(NotBack::Elsewhere) => {
            "You went on in the call on another device.".to_owned()
        }
        CallEnd::NotBack(NotBack::Out) => {
            "Your connection dropped, and the call went on without you.".to_owned()
        }
        CallEnd::NotBack(NotBack::NoAccess) => {
            "Your connection dropped, and you can no longer see this call's channel.".to_owned()
        }
        CallEnd::Lost(why) => format!("The connection to the call was lost: {why}"),
    };
    Some(said)
}

/// Why a call whose line was lost for good could not be come back to,
/// after "Couldn't rejoin the call." ([`CallEnd::rejoinable`] ends).
pub fn not_back(end: &CallEnd) -> String {
    match end {
        CallEnd::Lost(why) => why.clone(),
        _ => "The call went on without you.".to_owned(),
    }
}

/// "1 minute", "42 minutes", "2 hours 5 minutes"; `None` under a minute.
fn minutes(seconds: u64) -> Option<String> {
    let minutes = seconds / 60;
    let (hours, minutes) = (minutes / 60, minutes % 60);
    let plural = |n: u64, one: &str| {
        if n == 1 {
            format!("1 {one}")
        } else {
            format!("{n} {one}s")
        }
    };
    match (hours, minutes) {
        (0, 0) => None,
        (0, m) => Some(plural(m, "minute")),
        (h, 0) => Some(plural(h, "hour")),
        (h, m) => Some(format!("{} {}", plural(h, "hour"), plural(m, "minute"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at_ten_forty() -> Zoned {
        "2026-12-09T10:40:00+00:00[UTC]".parse().unwrap()
    }

    fn ended_after(duration: Option<u64>, reason: CallEndReason) -> CallEnd {
        CallEnd::Ended {
            reason,
            by: None,
            duration,
        }
    }

    #[test]
    fn an_ended_call_says_when_and_how_long_as_the_mockup_does() {
        let now = at_ten_forty();
        let said = |end: CallEnd| ended(&end, &now);
        assert_eq!(
            said(ended_after(Some(42 * 60 + 10), CallEndReason::Ended)).as_deref(),
            Some("The call ended at 10:40, after 42 minutes")
        );
        assert_eq!(
            said(ended_after(Some(61), CallEndReason::Empty)).as_deref(),
            Some("The call ended at 10:40, after 1 minute")
        );
        assert_eq!(
            said(ended_after(Some(2 * 3600 + 300), CallEndReason::Ended)).as_deref(),
            Some("The call ended at 10:40, after 2 hours 5 minutes")
        );
        assert_eq!(
            said(ended_after(Some(20), CallEndReason::Ended)).as_deref(),
            Some("The call ended at 10:40")
        );
        assert_eq!(
            said(ended_after(None, CallEndReason::Ended)).as_deref(),
            Some("The call ended at 10:40")
        );
    }

    #[test]
    fn leaving_says_nothing_and_being_removed_says_so() {
        let now = at_ten_forty();
        let left = |reason| CallEnd::Left { reason, by: None };
        assert_eq!(ended(&left(ParticipantLeftReason::Left), &now), None);
        assert_eq!(ended(&left(ParticipantLeftReason::Switched), &now), None);
        assert_eq!(
            ended(&left(ParticipantLeftReason::Removed), &now).as_deref(),
            Some("You were taken out of the call.")
        );
        assert!(
            ended(&CallEnd::Lost("refused".into()), &now)
                .unwrap()
                .ends_with("refused")
        );
    }

    #[test]
    fn a_call_not_come_back_to_says_why_as_the_mockup_does() {
        assert_eq!(
            not_back(&CallEnd::Lost("forumall.app isn't answering.".into())),
            "forumall.app isn't answering."
        );
        assert_eq!(
            not_back(&CallEnd::NotBack(NotBack::Out)),
            "The call went on without you."
        );
        // Not offered Rejoin: the channel says why, with the call on.
        let gone = ended(&CallEnd::NotBack(NotBack::NoAccess), &crate::dates::now());
        assert!(gone.unwrap().contains("can no longer see"));
    }

    #[test]
    fn every_notice_says_why_in_words() {
        assert!(
            notice(&Notice::MediaFailed("the codec failed".into())).ends_with("the codec failed")
        );
        assert!(notice(&Notice::VideoLimit).contains("as many cameras"));
        assert!(notice(&Notice::CameraStopped).contains("turned off"));
        assert!(notice(&Notice::MicrophoneLost).contains("you're muted"));
        assert_eq!(
            notice(&Notice::NotSaved("You are muted by a moderator.".into())),
            "That didn't change: You are muted by a moderator."
        );
    }
}
