use std::time::Duration;

use postrinch_ofscp::ofscp_core::wire::ErrorCode;
use postrinch_ofscp::{Error, Problem};
use postrinch_store::SocialAccountState;

use super::*;

fn answer(status: u16, code: Option<&str>, detail: Option<&str>) -> SocialError {
    let mut problem = Problem {
        authority: "groups.example".into(),
        status,
        error_code: code.map(ErrorCode::from),
        title: None,
        detail: detail.map(str::to_owned),
        retry_after: None,
    };
    if status == 429 {
        problem.retry_after = Some(Duration::from_secs(120));
    }
    SocialError::Transport(Error::Problem(Box::new(problem)))
}

#[test]
fn a_refusal_says_what_was_refused_in_the_provider_s_words() {
    assert_eq!(
        said(&answer(
            403,
            Some("forbidden"),
            Some("Only admins post here")
        )),
        "groups.example does not allow this: “Only admins post here”."
    );
    // A proxy's answer: no problem details, the status alone.
    assert_eq!(
        said(&answer(403, None, None)),
        "groups.example does not allow this."
    );
    assert_eq!(
        said(&answer(404, Some("not_found"), None)),
        "groups.example no longer has this; it may have been deleted."
    );
    assert_eq!(
        said(&answer(413, Some("payload_too_large"), None)),
        "This is larger than groups.example takes."
    );
}

#[test]
fn an_unusable_recovery_token_asks_for_a_new_one_and_never_says_why() {
    // The provider's words are not quoted: the spec keeps why to itself.
    assert_eq!(
        said(&answer(
            400,
            Some("recovery_token_invalid"),
            Some("expired")
        )),
        "This recovery code cannot be used: it may have expired or been used already. \
         Ask for a new one."
    );
}

#[test]
fn a_person_s_refusal_says_so_and_never_why() {
    // Their provider's words could tell a block from their settings.
    assert_eq!(
        said(&answer(403, Some("dm_refused"), Some("blocked"))),
        "The person this is for does not accept this from you, so it was not done."
    );
    assert!(
        said(&answer(403, Some("dm_request_pending"), Some("x"))).contains("not been accepted")
    );
    assert_eq!(
        said(&answer(403, Some("contact_refused"), Some("blocked"))),
        "This person is not taking your contact request."
    );
    assert_eq!(
        said(&answer(409, Some("call_full"), None)),
        "This call is full."
    );
    assert!(said(&answer(409, Some("video_limit"), None)).contains("cameras and screens"));
    // None reads as a plain permission refusal.
    for code in ["dm_refused", "dm_request_pending", "contact_refused"] {
        assert!(
            !said(&answer(403, Some(code), None)).contains("does not allow"),
            "{code}"
        );
    }
}

#[test]
fn a_federation_refusal_is_told_apart_from_a_permission() {
    let text = said(&answer(403, Some("federation_denied"), Some("policy")));
    assert_eq!(
        text,
        "groups.example does not take requests from your provider, so this cannot reach it \
         from your account."
    );
    // The code alone tells it, never the status.
    assert!(!said(&answer(403, Some("forbidden"), None)).contains("your provider"));
}

#[test]
fn a_busy_provider_says_when_to_try_again() {
    // A group change answered 429 after the transport's own retries.
    assert_eq!(
        said(&answer(429, Some("too_many_requests"), Some("slow down"))),
        "groups.example is busy just now. Try again in 2 minutes."
    );
    assert_eq!(
        said(&answer(503, None, None)),
        "groups.example is busy just now. Try again in a while."
    );
    assert_eq!(
        said(&answer(500, Some("internal_error"), Some("stack trace"))),
        "groups.example had a problem and could not do this just now. Try again in a while."
    );
    assert_eq!(
        said(&answer(502, None, None)),
        "groups.example had a problem and could not do this just now. Try again in a while."
    );
}

#[test]
fn a_change_tried_again_by_itself_does_not_ask_the_person_to() {
    assert_eq!(
        said_retried(&answer(429, Some("too_many_requests"), None)),
        "groups.example is busy just now."
    );
    assert_eq!(
        said_retried(&answer(500, None, None)),
        "groups.example had a problem and could not do this just now."
    );
}

#[test]
fn a_timeout_is_not_a_refusal() {
    assert_eq!(
        said(&answer(408, None, None)),
        "groups.example took too long to answer. Try again in a while."
    );
}

#[test]
fn the_provider_s_full_stop_is_not_doubled() {
    assert_eq!(
        said(&answer(
            403,
            Some("forbidden"),
            Some("Only admins post here.")
        )),
        "groups.example does not allow this: “Only admins post here.”"
    );
}

#[test]
fn try_again_rounds_up() {
    let in_secs = |s| try_again(Some(Duration::from_secs(s)), Retry::ByThem);
    assert_eq!(in_secs(5), " Try again in a minute.");
    assert_eq!(in_secs(61), " Try again in 2 minutes.");
    assert_eq!(in_secs(7200), " Try again in 2 hours.");
}

#[test]
fn an_account_that_cannot_sign_says_what_to_do() {
    let signed_out = SocialError::Unusable {
        actor: "ada@home.example".into(),
        state: SocialAccountState::NeedsSignIn,
    };
    assert_eq!(
        said(&signed_out),
        "@ada@home.example is signed out. Sign in again."
    );
    let gone = SocialError::NoAccount("ada@home.example".into());
    assert_eq!(
        said(&gone),
        "@ada@home.example is no longer on this computer."
    );
}

#[test]
fn every_error_reads_as_sentences() {
    let errors = [
        answer(400, Some("bad_request"), Some("x")),
        answer(401, Some("unauthorized"), None),
        answer(409, Some("conflict"), None),
        answer(403, Some("dm_refused"), None),
        answer(403, Some("dm_request_pending"), None),
        answer(403, Some("contact_refused"), None),
        answer(409, Some("call_full"), Some("x")),
        answer(409, Some("video_limit"), None),
        answer(418, None, None),
        SocialError::InviteUsedUp,
        SocialError::Task("boom".into()),
        SocialError::NotAGroup("x".into()),
        SocialError::OwnerCannotLeave {
            group: "g".into(),
            provider: "groups.example".into(),
            detail: None,
        },
        SocialError::LeftButListed {
            group: "g".into(),
            home: "home.example".into(),
            source: Box::new(answer(503, None, None)),
        },
        SocialError::LeftButKept {
            group: "g".into(),
            source: Box::new(SocialError::Task("boom".into())),
        },
    ];
    for error in errors {
        let text = said(&error);
        let first = text.chars().next().unwrap();
        assert!(
            first.is_uppercase() || first == '@' || text.starts_with("groups."),
            "{text}"
        );
        assert!(text.ends_with('.'), "{text}");
        assert!(!text.contains("boom"), "{text}");
    }
}

#[test]
fn a_fragment_kept_by_an_older_version_reads_as_a_sentence() {
    assert_eq!(
        sentence("its place is no longer kept"),
        "Its place is no longer kept."
    );
    assert_eq!(sentence("Done."), "Done.");
    // A sentence that begins with a provider's domain is one already.
    assert_eq!(
        sentence("groups.example does not allow this."),
        "groups.example does not allow this."
    );
    assert_eq!(sentence("  "), "");
    // A fragment that begins with a domain keeps its case.
    assert_eq!(
        sentence("forumall.app refused: no"),
        "forumall.app refused: no."
    );
}

#[test]
fn a_dropped_connection_asks_the_person_to_try_again_only_when_it_is_theirs_to() {
    let dropped = SocialError::Socket(postrinch_ofscp::ws::RequestError::TimedOut);
    assert_eq!(
        said(&dropped),
        "The connection to the provider dropped before it answered. Try again in a while."
    );
    assert_eq!(
        said_retried(&dropped),
        "The connection to the provider dropped before it answered."
    );
}

#[test]
fn an_owner_refused_leaving_is_told_so_and_not_that_something_changed() {
    let refused = SocialError::OwnerCannotLeave {
        group: "https://forumall.example/api/groups/g".into(),
        provider: "forumall.example".into(),
        detail: Some("the owner must transfer ownership before leaving".into()),
    };
    assert_eq!(
        said(&refused),
        "You own this group, so forumall.example won\u{2019}t let you leave yet: \
         \u{201c}the owner must transfer ownership before leaving\u{201d}."
    );
    assert_eq!(
        owner_cannot_leave("Rust Audio", "forumall.example", None),
        "You own Rust Audio, so forumall.example won\u{2019}t let you leave yet."
    );
}

/// The group's panel may offer leaving it again or, once a sync finds it
/// unconfirmed, only removing it: the words fit either.
#[test]
fn a_leave_home_still_lists_says_to_leave_again_or_remove() {
    let listed = SocialError::LeftButListed {
        group: "g".into(),
        home: "home.example".into(),
        source: Box::new(answer(503, Some("service_unavailable"), None)),
    };
    let text = said(&listed);
    assert!(text.starts_with("You have left this group, but home.example still lists it among yours. groups.example is busy just now."), "{text}");
    assert!(
        text.ends_with("To finish, leave it again, or remove it from your list."),
        "{text}"
    );
    assert!(listed.worth_retrying());
}
