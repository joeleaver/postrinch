//! What a provider's refusal means for the account that was refused.

use postrinch_ofscp::http::Client;
use postrinch_ofscp::ofscp_core::wire::ErrorCode;
use postrinch_ofscp::{Error, Identity, SKEW_WINDOW_SECS};
use postrinch_store::SocialAccountState;

use crate::{Social, SocialError, SocialResult};

impl Social {
    /// A signed request's answer, made by `identity` through `client`. A
    /// signature the home provider refuses marks the account with the
    /// state [`account_state`] gives: home is the key's only judge (§4.6).
    /// Another provider's refusal is only an error.
    pub(crate) async fn checked<T>(
        &self,
        identity: &Identity,
        client: &Client,
        result: postrinch_ofscp::Result<T>,
    ) -> SocialResult<T> {
        let error = match result {
            Ok(value) => return Ok(value),
            Err(error) => error,
        };
        let is_home = client.provider().endpoint().authority() == identity.actor().domain();
        match account_state(client, &error) {
            Some(state) if is_home => {
                let actor = identity.actor();
                tracing::warn!(%actor, ?state, %error, "signature refused");
                let key_id = Some(identity.key_id().to_owned());
                let otherwise = SocialError::Transport(error);
                Err(self.mark(actor, key_id, state, otherwise).await?)
            }
            _ => Err(SocialError::Transport(error)),
        }
    }
}

/// The state a signed request's failure puts its account in, if any.
///
/// A `401` on a signed request means the signature was refused (§4.5).
/// The transport has already signed again on the provider's clock where
/// its `Date` showed the clock was to blame, so what is left is the key:
/// revoked, or unknown to the provider. The person signs in again
/// ([`SocialAccountState::NeedsSignIn`]). But when this computer's clock
/// is itself further from the provider's than signatures allow, every
/// signature rests on the offset learned from the provider; a refusal then
/// is put down to the clock ([`SocialAccountState::ClockSkewed`]), which
/// the person sets right, as a new key would be refused all the same.
pub(crate) fn account_state(client: &Client, error: &Error) -> Option<SocialAccountState> {
    if !error
        .problem()
        .is_some_and(|p| p.is(&ErrorCode::Unauthorized))
    {
        return None;
    }
    let offset = client.provider().clock().offset_secs();
    Some(if offset.abs() >= SKEW_WINDOW_SECS {
        SocialAccountState::ClockSkewed
    } else {
        SocialAccountState::NeedsSignIn
    })
}

/// Whether `error` is a `403` that says the caller may not see it: its
/// code `forbidden`, or none known. A `403 federation_denied` is not one:
/// it refuses the caller's provider, and says nothing about a membership
/// or permission (§8 *Authorization*).
pub(crate) fn is_forbidden(error: &Error) -> bool {
    error.problem().is_some_and(|p| p.is(&ErrorCode::Forbidden))
}

/// Whether `error` says the thing asked for is out of this account's
/// reach: a `404` or a `403`, whatever its code, but for a signature
/// refused ([`account_state`]). Such a group or channel is left out of a
/// sync, not a reason to stop it. It does not say that it is gone: only
/// [`says_not_found`] and [`says_forbidden`] can.
pub(crate) fn is_out_of_reach(error: &Error) -> bool {
    error.problem().is_some_and(|p| {
        let by_status = matches!(p.status, 403 | 404) && !p.is(&ErrorCode::Unauthorized);
        by_status || p.is(&ErrorCode::NotFound) || p.is(&ErrorCode::Forbidden)
    })
}

/// Whether `error` is a `404` whose `errorCode` is `not_found`, as the
/// provider itself says it: never one a proxy answered, or one whose code
/// is not known here.
pub(crate) fn says_not_found(error: &Error) -> bool {
    error
        .problem()
        .is_some_and(|p| p.says(404, &ErrorCode::NotFound))
}

/// Whether `error` is a `403` whose `errorCode` is `forbidden`.
pub(crate) fn says_forbidden(error: &Error) -> bool {
    error
        .problem()
        .is_some_and(|p| p.says(403, &ErrorCode::Forbidden))
}

/// Whether `error`, the answer to revoking a key through `client`, says
/// the key is gone already: a `404`, or a `401` put down to the key
/// (revoked, so it can no longer sign its own revocation). A `401` put
/// down to the clock is not: the key may well still be registered.
pub(crate) fn key_already_gone(client: &Client, error: &Error) -> bool {
    error.problem().is_some_and(|p| p.is(&ErrorCode::NotFound))
        || account_state(client, error) == Some(SocialAccountState::NeedsSignIn)
}

#[cfg(test)]
mod tests {
    use postrinch_ofscp::Problem;

    use super::*;

    fn refusal(status: u16, code: Option<ErrorCode>) -> Error {
        Error::Problem(Box::new(Problem {
            authority: "groups.example".into(),
            status,
            error_code: code,
            title: None,
            detail: None,
            retry_after: None,
        }))
    }

    #[test]
    fn forbidden_is_a_permission_and_federation_denied_is_not() {
        assert!(is_forbidden(&refusal(403, Some(ErrorCode::Forbidden))));
        assert!(is_forbidden(&refusal(403, None)));
        let denied = refusal(403, Some(ErrorCode::FederationDenied));
        assert!(!is_forbidden(&denied));
        assert!(!says_forbidden(&denied));
        // Still out of reach: a sync leaves the group out, and keeps it.
        assert!(is_out_of_reach(&denied));
    }
}
