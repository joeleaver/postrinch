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
        SocialError::Transport(error) => said_of(error),
        SocialError::Socket(error) => said_on_socket(error),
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
        SocialError::NotAGroup(_) => "That is not the address of a group.".into(),
        SocialError::NotAChannel(_) => "That is not the address of a channel.".into(),
        SocialError::NotAnId(_) | SocialError::NotATime(_) => {
            "Postrinch could not make sense of what it was given. The log says more.".into()
        }
    }
}

/// What the person is told of a request to a provider that failed.
pub fn said_of(error: &Error) -> String {
    match error {
        Error::Network { authority, .. } => format!(
            "{authority} could not be reached. Check that this computer is online; \
             if it is, {authority} may be down for now."
        ),
        Error::Problem(problem) => said_of_problem(problem),
        Error::Stalled { authority, .. } => {
            format!("{authority} stopped answering partway. Try again in a while.")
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
fn said_of_problem(problem: &Problem) -> String {
    let at = &problem.authority;
    let words = problem
        .detail
        .as_ref()
        .or(problem.title.as_ref())
        .filter(|_| problem.is_refusal())
        .map(|w| w.trim())
        .filter(|w| !w.is_empty());
    let quoted = |sentence: String| match words {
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
        Some(ErrorCode::Forbidden) => quoted(format!("{at} does not allow this")),
        Some(ErrorCode::NotFound) => {
            quoted(format!("{at} no longer has this; it may have been deleted"))
        }
        Some(ErrorCode::Conflict) => quoted(format!(
            "This changed at {at} meanwhile, so it was not done. Try again"
        )),
        Some(ErrorCode::PayloadTooLarge) => quoted(format!("This is larger than {at} takes")),
        Some(ErrorCode::BadRequest) => quoted(format!("{at} could not take this as it was sent")),
        Some(ErrorCode::RegistrationClosed) => format!("{at} is not taking new accounts."),
        Some(ErrorCode::InviteRequired) => format!("{at} takes new accounts by invite only."),
        Some(ErrorCode::Unauthorized) => {
            format!("{at} could not confirm it is you just now. Try again in a while.")
        }
        Some(
            ErrorCode::TooManyRequests
            | ErrorCode::SubscriptionLimit
            | ErrorCode::ServiceUnavailable,
        ) => format!("{at} is busy just now. {}", try_again(problem.retry_after)),
        Some(ErrorCode::InternalError) => format!(
            "{at} had a problem and could not do this just now. {}",
            try_again(problem.retry_after)
        ),
        _ if problem.status >= 500 => format!(
            "{at} had a problem and could not do this just now. {}",
            try_again(problem.retry_after)
        ),
        _ => quoted(format!("{at} would not do this")),
    }
}

/// When to try again, as a provider's `Retry-After` says, if it gave one.
fn try_again(after: Option<Duration>) -> String {
    let Some(after) = after else {
        return "Try again in a while.".into();
    };
    match after.as_secs() {
        0..=59 => "Try again in a minute.".into(),
        60..=5399 => {
            let minutes = after.as_secs().div_ceil(60);
            format!("Try again in {minutes} minutes.")
        }
        secs => {
            let hours = secs.div_ceil(3600);
            format!("Try again in {hours} hours.")
        }
    }
}

/// A command on a provider's socket that failed.
fn said_on_socket(error: &RequestError) -> String {
    match error {
        RequestError::Closed(_) | RequestError::TimedOut => {
            "The connection to the provider dropped before it answered. Try again in a while."
                .into()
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
    let mut out: String = first.to_uppercase().chain(chars).collect();
    out.push('.');
    out
}

#[cfg(test)]
#[path = "said_tests.rs"]
mod tests;
