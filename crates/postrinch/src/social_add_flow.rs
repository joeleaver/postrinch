//! Adding an OFSCP account, the part with no window in it
//! (design/mockups/ofscp-add-account.html): reading the handle typed, what
//! discovery found as the dialog shows it, and where each failure leaves
//! the person. The signals and the slow work are in `social_add`.

use postrinch_social::said;
use postrinch_social::{Found, SocialError};
use postrinch_store::SocialAccountState;

/// Where the dialog is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SocialStep {
    /// The handle, before discovery.
    Handle,
    /// Discovery answered: the provider found, and the password.
    Found,
    /// Signing in, making the key and the first sync, as they run.
    Signing,
    /// The provider refused the signatures for this computer's clock.
    Skew,
    /// Making an account, on a provider's site in the browser.
    Create,
    /// Signing an added account in again: the password only.
    Again,
}

/// What discovery found, as the dialog shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Provider {
    /// The account's actor, canonical: `joe@forumall.app`.
    pub actor: String,
    /// The provider's domain.
    pub domain: String,
    /// The software it runs, as it names itself.
    pub name: String,
    /// The protocol version it speaks.
    pub version: String,
}

impl Provider {
    pub fn of(found: &Found) -> Self {
        let provider = &found.discovery.provider;
        Self {
            actor: found.actor.to_string(),
            domain: provider.domain.to_string(),
            name: provider.software.name.clone(),
            version: provider.protocol_version.clone(),
        }
    }

    /// Where it is reached: `https://forumall.app · wss://forumall.app/api/ws`.
    pub fn addresses(&self) -> String {
        format!("https://{0} · wss://{0}/api/ws", self.domain)
    }
}

/// The handle as typed, made ready for discovery: spaces and a leading
/// `@` dropped, as people write `@joe@forumall.app` too.
pub fn handle_typed(typed: &str) -> String {
    let typed = typed.trim();
    typed.strip_prefix('@').unwrap_or(typed).to_owned()
}

/// An actor as Postrinch writes it to the person: `@joe@forumall.app`.
pub fn shown_actor(actor: &str) -> String {
    format!("@{actor}")
}

/// The domain of an actor (`joe@forumall.app` → `forumall.app`).
pub fn domain_of(actor: &str) -> &str {
    actor.rsplit_once('@').map_or(actor, |(_, domain)| domain)
}

/// Where a failure leaves the dialog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failed {
    /// Back on `step`, saying why.
    On { step: SocialStep, error: String },
    /// On the clock step.
    Skew,
}

/// Where discovery's failure for `handle` leaves the person: on the
/// handle, saying plainly what was wrong.
pub fn look_up_failed(handle: &str, error: &SocialError) -> Failed {
    let error = match error {
        SocialError::NotAnActor { .. } => {
            format!("“{handle}” is not a handle. A handle is written you@provider.")
        }
        SocialError::AlreadyAdded(actor) => format!("{} is already added.", shown_actor(actor)),
        SocialError::Transport(e) if e.problem().is_none_or(|p| p.status == 404) => format!(
            "No OFSCP provider answered at {}. Check the handle, and that this computer is online.",
            domain_of(handle)
        ),
        other => said(other),
    };
    Failed::On {
        step: SocialStep::Handle,
        error,
    }
}

/// Where signing in's failure leaves the person: `back` is the step that
/// asked for the password (the provider found, or signing in again).
/// `signed_in` is whether the provider had taken the password: what failed
/// then is what came after it.
pub fn sign_in_failed(back: SocialStep, error: &SocialError, signed_in: bool) -> Failed {
    let error = match error {
        SocialError::Unusable {
            state: SocialAccountState::ClockSkewed,
            ..
        } => return Failed::Skew,
        SocialError::WrongPassword { .. } => "The handle or password is wrong.".to_owned(),
        SocialError::AlreadyAdded(actor) => format!("{} is already added.", shown_actor(actor)),
        SocialError::NotOffered { domain, what } if signed_in => format!(
            "{domain} signed you in, but doesn't offer {what}, so Postrinch can't use it yet."
        ),
        other if signed_in => {
            format!(
                "Signing in worked, but adding the account failed. {}",
                said(other)
            )
        }
        other => format!("Signing in failed. {}", said(other)),
    };
    Failed::On { step: back, error }
}

/// What the clock step says, with the provider's clock `offset_secs`
/// ahead of this one's (behind when negative).
pub fn skew_text(domain: &str, offset_secs: i64) -> String {
    let minutes = (offset_secs.unsigned_abs() + 30) / 60;
    let by = match minutes {
        0 => "more than signatures allow".to_owned(),
        1 => "1 minute".to_owned(),
        n => format!("{n} minutes"),
    };
    format!(
        "{domain}'s clock and this computer's differ by {by}, so it refuses Postrinch's requests. Set this computer's clock to set itself (Settings › Date & Time), then try again."
    )
}

/// The page where an account is made on `provider` (an address typed, or
/// a known provider's domain): its site, in the browser. `None` when what
/// was typed is no address.
pub fn sign_up_page(provider: &str) -> Option<String> {
    let typed = provider.trim().trim_end_matches('/');
    let host = typed
        .strip_prefix("https://")
        .or_else(|| typed.strip_prefix("http://"))
        .unwrap_or(typed);
    let is_host = !host.is_empty()
        && host.contains('.')
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':'));
    is_host.then(|| format!("https://{}", host.to_ascii_lowercase()))
}

#[cfg(test)]
#[path = "social_add_flow_tests.rs"]
mod tests;
