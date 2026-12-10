//! What the person is told of an error: one or two plain sentences saying
//! what happened and, where there is one, what to do about it.
//!
//! An error's `Display` is for the log: it keeps the status, the code and
//! what the HTTP library saw. What reaches the window, and what the outbox
//! keeps for a change that was not sent, is [`said`] of it instead.

use std::time::Duration;

use postrinch_ofscp::ofscp_core::wire::ErrorCode;
use postrinch_ofscp::ws::RequestError;
use postrinch_ofscp::{Error, Problem};
use postrinch_store::SocialAccountState;

use crate::SocialError;

/// What the person is told of `error`.
pub fn said(error: &SocialError) -> String {
    said_as(error, Retry::ByThem)
}

/// What the person is told of `error` on a change Postrinch tries again by
/// itself: the same, without telling them to try again.
pub fn said_retried(error: &SocialError) -> String {
    said_as(error, Retry::ByItself)
}

/// Who tries a failed request again: the person, or Postrinch itself.
#[derive(Clone, Copy, PartialEq)]
enum Retry {
    ByThem,
    ByItself,
}

fn said_as(error: &SocialError, retry: Retry) -> String {
    match error {
        SocialError::NotAnActor { .. } => "Type an address, such as @name@provider.example.".into(),
        SocialError::WithYourself(_) => "That is your own address.".into(),
        SocialError::NoSuchPerson(actor) => {
            let (handle, domain) = actor.rsplit_once('@').unwrap_or((actor, actor));
            format!("{domain} knows nobody called @{handle}. Check the address.")
        }
        SocialError::AlreadyAdded(actor) => format!("@{actor} is already on this computer."),
        SocialError::NoAccount(actor) => format!("@{actor} is no longer on this computer."),
        SocialError::NoPlace { actor, .. } => {
            format!("@{actor} is no longer in this place: it may have been left.")
        }
        SocialError::NoDraft { .. } => "This message is no longer kept as a draft.".into(),
        SocialError::NotOnDraft { .. } => {
            "The file is not in this message any more. Add it again.".into()
        }
        SocialError::WrongPassword { .. } => "The handle or password is wrong.".into(),
        SocialError::Unusable { actor, state } => unusable(actor, *state),
        SocialError::NotOffered { domain, what } => {
            format!("{domain} doesn't offer {what}, which Postrinch needs.")
        }
        SocialError::Transport(error) => said_transport(error, retry),
        SocialError::Socket(error) => said_on_socket(error, retry),
        SocialError::EndlessPages { provider, .. } => format!(
            "{provider} sends this place's older messages in pages that never end, so they \
             can't be read."
        ),
        SocialError::Store(_) | SocialError::Task(_) => {
            "Postrinch could not do this on this computer. Try again; if it keeps happening, \
             the log says why."
                .into()
        }
        SocialError::Keychain(_) => {
            "The system keyring did not answer. Check that it is unlocked, then try again.".into()
        }
        SocialError::DamagedKey { actor, .. } => {
            format!("The key kept for @{actor} is damaged. Sign in again.")
        }
        SocialError::MediaTooLarge { .. } => "This file is too large to keep here.".into(),
        SocialError::MediaDamaged { .. } => "This file arrived damaged.".into(),
        SocialError::NotAnInviteLink(_) => {
            "That is not an invite link. One reads https://provider/invite/….".into()
        }
        SocialError::InviteNotValid => {
            "This invite has expired or was revoked. Ask whoever sent it for a new one.".into()
        }
        SocialError::InviteUsedUp => {
            "This invite has been used up. Ask whoever sent it for a new one.".into()
        }
        SocialError::InviteOnly { .. } => "This group takes members by invite only.".into(),
        SocialError::JoinRefused { detail, .. } => match detail {
            Some(detail) => format!("This group does not let you join: “{detail}”."),
            None => "This group does not let you join.".into(),
        },
        SocialError::OwnerCannotLeave {
            provider, detail, ..
        } => owner_cannot_leave("this group", provider, detail.as_deref()),
        SocialError::LeftButListed { home, source, .. } => format!(
            "You have left this group, but {home} still lists it among yours. {} To finish, \
             leave it again, or remove it from your list.",
            said_as(source, retry)
        ),
        SocialError::LeftButKept { .. } => "You have left this group, but Postrinch could not \
             forget it on this computer. To finish, remove it from your list."
            .into(),
        SocialError::NotAGroup(_) => "That is not the address of a group.".into(),
        SocialError::NotAChannel(_) => "That is not the address of a channel.".into(),
        SocialError::NoCalls {
            provider,
            direct: true,
        } => format!(
            "{provider} doesn't host calls between two people, so this person can't be called."
        ),
        SocialError::NoCalls { provider, .. } => format!("{provider} doesn't host calls."),
        SocialError::CallConnect { provider, source } => match &**source {
            postrinch_ofscp::ws::ConnectError::Refused {
                error: Some(refusal),
                ..
            } => said_of_problem(&Problem::from_ws(provider, refusal), retry),
            _ => format!(
                "{provider} could not be reached for the call. Check that this computer is \
                 online.{}",
                try_again(None, retry)
            ),
        },
        SocialError::CallOver => "This call has ended.".into(),
        SocialError::CallReconnecting => {
            "The call is reconnecting. Try again once it is back.".into()
        }
        SocialError::NotAnId(_) | SocialError::NotATime(_) => {
            "Postrinch could not make sense of what it was given. The log says more.".into()
        }
    }
}

/// What the person is told when `provider` will not let its owner leave
/// `group` (as the sentence names it), with its own words, if any (§5.7
/// `409`). Not "this changed meanwhile", which a `409` says elsewhere.
pub fn owner_cannot_leave(group: &str, provider: &str, words: Option<&str>) -> String {
    let sentence = format!("You own {group}, so {provider} won\u{2019}t let you leave yet");
    match words {
        Some(words) if words.ends_with(['.', '!', '?', '\u{2026}']) => {
            format!("{sentence}: \u{201c}{words}\u{201d}")
        }
        Some(words) => format!("{sentence}: \u{201c}{words}\u{201d}."),
        None => format!("{sentence}."),
    }
}

/// What the person is told of a request to a provider that failed.
pub fn said_of(error: &Error) -> String {
    said_transport(error, Retry::ByThem)
}

fn said_transport(error: &Error, retry: Retry) -> String {
    match error {
        Error::Network { authority, .. } => format!(
            "{authority} could not be reached. Check that this computer is online; \
             if it is, {authority} may be down for now."
        ),
        Error::Problem(problem) => said_of_problem(problem, retry),
        Error::Stalled { authority, .. } => {
            let then = try_again(None, retry);
            format!("{authority} stopped answering partway.{then}")
        }
        Error::Decode { authority, .. }
        | Error::TooLarge { authority, .. }
        | Error::Redirect { authority, .. }
        | Error::UnexpectedStatus { authority, .. }
        | Error::WrongDomain { authority, .. } => format!(
            "{authority} answered in a way Postrinch cannot use. It may not follow OFSCP as \
             Postrinch does."
        ),
        Error::Read { path, .. } => {
            let name = path.file_name().map_or_else(
                || path.display().to_string(),
                |n| n.to_string_lossy().into_owned(),
            );
            format!("{name} could not be read. Check that it is still there.")
        }
        Error::MediaUrl { .. } => "This file's address cannot be fetched.".into(),
        Error::InvalidUpload(_) => "This file cannot be uploaded as it is.".into(),
        Error::Endpoint(_)
        | Error::Sign(_)
        | Error::Encode(_)
        | Error::NotHome { .. }
        | Error::Ident(_)
        | Error::Tls(_) => "Postrinch could not make this request. The log says why.".into(),
    }
}

/// A provider's error answer (§2.6, §7.3), by what it means rather than
/// its status: the provider's own words, when it gave any and refuses for
/// what was asked, follow in quotes.
fn said_of_problem(problem: &Problem, retry: Retry) -> String {
    let at = &problem.authority;
    let then = try_again(problem.retry_after, retry);
    let words = problem.words().filter(|_| problem.is_refusal());
    let words = words.as_deref();
    // The provider's words keep their own full stop, if they end in one.
    let quoted = |sentence: String| match words {
        Some(words) if words.ends_with(['.', '!', '?', '…']) => format!("{sentence}: “{words}”"),
        Some(words) => format!("{sentence}: “{words}”."),
        None => format!("{sentence}."),
    };
    // A federation refusal is told by its own code only (§7.3), never by
    // a `403` alone.
    if problem.is_federation_denied() {
        return format!(
            "{at} does not take requests from your provider, so this cannot reach it from \
             your account."
        );
    }
    match problem.effective_code() {
        // A person's refusal never says why (§6.8, §6.9): a block, a
        // declined conversation or their DM settings read alike, and so
        // they are told alike, without the provider's words.
        Some(ErrorCode::DmRefused) => {
            "The person this is for does not accept this from you, so it was not done.".into()
        }
        Some(ErrorCode::DmRequestPending) => {
            "Your message request has not been accepted yet, so this cannot be sent until it is."
                .into()
        }
        Some(ErrorCode::ContactRefused) => "This person is not taking your contact request.".into(),
        Some(ErrorCode::CallFull) => quoted("This call is full".into()),
        Some(ErrorCode::VideoLimit) => {
            quoted("This call already has as many cameras and screens on as it allows".into())
        }
        Some(ErrorCode::Forbidden) => quoted(format!("{at} does not allow this")),
        Some(ErrorCode::NotFound) => {
            quoted(format!("{at} no longer has this; it may have been deleted"))
        }
        Some(ErrorCode::Conflict) => quoted(format!(
            "This changed at {at} meanwhile, so it was not done"
        )),
        Some(ErrorCode::PayloadTooLarge) => quoted(format!("This is larger than {at} takes")),
        Some(ErrorCode::BadRequest) => quoted(format!("{at} could not take this as it was sent")),
        // The provider never says why a token is unusable (§4.1.3), so
        // neither do we: unknown, expired, used or superseded read alike.
        Some(ErrorCode::RecoveryTokenInvalid) => {
            "This recovery code cannot be used: it may have expired or been used already. \
             Ask for a new one."
                .into()
        }
        Some(ErrorCode::RegistrationClosed) => format!("{at} is not taking new accounts."),
        Some(ErrorCode::InviteRequired) => format!("{at} takes new accounts by invite only."),
        Some(ErrorCode::Unauthorized) => {
            format!("{at} could not confirm it is you just now.{then}")
        }
        Some(
            ErrorCode::TooManyRequests
            | ErrorCode::SubscriptionLimit
            | ErrorCode::ServiceUnavailable,
        ) => format!("{at} is busy just now.{then}"),
        Some(ErrorCode::InternalError) => {
            format!("{at} had a problem and could not do this just now.{then}")
        }
        _ if problem.status >= 500 => {
            format!("{at} had a problem and could not do this just now.{then}")
        }
        // Request Timeout: nothing was refused.
        _ if problem.status == 408 => format!("{at} took too long to answer.{then}"),
        _ => quoted(format!("{at} would not do this")),
    }
}

/// When to try again, as a provider's `Retry-After` says, if it gave one,
/// with the space before it; nothing when Postrinch tries again itself.
fn try_again(after: Option<Duration>, retry: Retry) -> String {
    if retry == Retry::ByItself {
        return String::new();
    }
    let Some(after) = after else {
        return " Try again in a while.".into();
    };
    match after.as_secs() {
        0..=59 => " Try again in a minute.".into(),
        60..=5399 => {
            let minutes = after.as_secs().div_ceil(60);
            format!(" Try again in {minutes} minutes.")
        }
        secs => {
            let hours = secs.div_ceil(3600);
            format!(" Try again in {hours} hours.")
        }
    }
}

/// A command on a provider's socket that failed.
fn said_on_socket(error: &RequestError, retry: Retry) -> String {
    match error {
        RequestError::Closed(_) | RequestError::TimedOut => {
            let then = try_again(None, retry);
            format!("The connection to the provider dropped before it answered.{then}")
        }
        RequestError::Rejected(_) => "The provider would not do this.".into(),
        RequestError::Malformed(_) | RequestError::Unexpected(_) | RequestError::Encode(_) => {
            "The provider answered in a way Postrinch cannot use.".into()
        }
    }
}

/// Why nothing can be done as `actor` until the person acts.
fn unusable(actor: &str, state: SocialAccountState) -> String {
    match state {
        SocialAccountState::ClockSkewed => format!(
            "This computer's clock is off, so @{actor} cannot sign anything. Set the clock \
             right, then sign in again."
        ),
        SocialAccountState::NeedsSignIn => format!("@{actor} is signed out. Sign in again."),
        SocialAccountState::Active => format!("@{actor} could not do this just now. Try again."),
    }
}

/// `text` as a sentence. For words kept by an older version, which kept a
/// fragment ("its place is no longer kept") where a sentence is kept now:
/// what ends as a sentence does is one already, and is left as it is (it
/// may begin with a provider's domain); a fragment gets a capital and a
/// full stop.
pub fn sentence(text: &str) -> String {
    let text = text.trim();
    if text.ends_with(['.', '!', '?', '…']) {
        return text.to_owned();
    }
    let mut chars = text.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    // A provider's domain ("forumall.app refused: …") keeps its case.
    let domain = text
        .split_whitespace()
        .next()
        .is_some_and(|w| w.contains('.'));
    let mut out: String = if domain {
        text.to_owned()
    } else {
        first.to_uppercase().chain(chars).collect()
    };
    out.push('.');
    out
}

#[cfg(test)]
#[path = "said_tests.rs"]
mod tests;
