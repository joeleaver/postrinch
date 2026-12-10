//! What can go wrong talking to a provider.

use std::fmt;
use std::path::PathBuf;
use std::time::Duration;

use ofscp_core::signing::CanonicalError;
use ofscp_core::wire::ErrorCode;

use crate::{EndpointError, TlsError};

/// A result of the transport.
pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Why a request to a provider failed.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The provider could not be reached, or the connection broke.
    #[error("cannot reach {authority}: {source}")]
    Network {
        /// The provider.
        authority: String,
        /// What reqwest saw, without the URL ([`Error::network`]).
        #[source]
        source: reqwest::Error,
    },
    /// The provider answered with an error (§2.6, §7.3).
    #[error("{0}")]
    Problem(Box<Problem>),
    /// A success response whose body is not what the spec says.
    #[error("{authority} sent a {expected} that does not decode: {source}")]
    Decode {
        /// The provider.
        authority: String,
        /// What was expected.
        expected: &'static str,
        /// Why it did not decode.
        #[source]
        source: serde_json::Error,
    },
    /// A response larger than this transport reads.
    #[error("{authority} sent a response over {limit} bytes")]
    TooLarge {
        /// The provider.
        authority: String,
        /// The limit.
        limit: usize,
    },
    /// An upload stopped moving, or its answer did not come in time.
    #[error("{authority}: no progress waiting for {waiting_for} in {after:?}")]
    Stalled {
        /// The provider.
        authority: String,
        /// What was awaited.
        waiting_for: &'static str,
        /// How long it was awaited.
        after: std::time::Duration,
    },
    /// A redirect. OFSCP endpoints are at fixed paths on the provider
    /// itself (§3.2) and a signature is bound to its authority (§4.4.2),
    /// so a redirect is never followed.
    #[error("{authority} redirected ({status}) to {location:?}")]
    Redirect {
        /// The provider.
        authority: String,
        /// The `3xx` status.
        status: u16,
        /// The origin it pointed to, when it named one. Not the rest: a
        /// path sent back may hold a secret, as an invite's does.
        location: Option<String>,
    },
    /// A success status the endpoint does not define.
    #[error("{authority} answered {status} where the spec gives {expected}")]
    UnexpectedStatus {
        /// The provider.
        authority: String,
        /// What it answered.
        status: u16,
        /// What the spec gives.
        expected: &'static str,
    },
    /// A discovery document for another provider (§3.1: `provider.domain`
    /// must be the provider's own canonical authority).
    #[error("{authority}'s discovery document says it is {found}")]
    WrongDomain {
        /// The provider asked.
        authority: String,
        /// The domain the document names.
        found: String,
    },
    /// No URL could be made.
    #[error(transparent)]
    Endpoint(#[from] EndpointError),
    /// A request could not be signed (a component held a line feed).
    #[error("cannot sign the request: {0}")]
    Sign(#[from] CanonicalError),
    /// A request body could not be serialized.
    #[error("cannot encode the request: {0}")]
    Encode(#[source] serde_json::Error),
    /// A file to upload could not be read.
    #[error("cannot read {path}: {source}")]
    Read {
        /// The file.
        path: PathBuf,
        /// Why.
        #[source]
        source: std::io::Error,
    },
    /// A media URL that cannot be fetched (§5.8: attachment URLs are
    /// `https`).
    #[error("cannot fetch {url:?}: {reason}")]
    MediaUrl {
        /// The URL.
        url: String,
        /// Why.
        reason: &'static str,
    },
    /// An upload that cannot be sent as given.
    #[error("cannot upload this: {0}")]
    InvalidUpload(&'static str),
    /// A call that only the signer's home provider takes, sent elsewhere:
    /// key management (§4.7), and uploads, which §5.8 sends to the home
    /// provider whatever they are for, naming that provider as `target`.
    #[error("this goes to {home}, the signer's home provider, not {authority}")]
    NotHome {
        /// The provider it was sent to.
        authority: String,
        /// The uploader's home provider.
        home: String,
    },
    /// A handle or identifier that is not valid (§2.2).
    #[error("{0}")]
    Ident(#[from] ofscp_core::IdentError),
    /// The TLS settings could not be made.
    #[error(transparent)]
    Tls(#[from] TlsError),
}

impl Error {
    /// What reqwest saw of a request to `authority`. Its URL is left out,
    /// as it may hold a secret (an invite's token, a media URL's
    /// signature) and errors are logged and shown.
    pub(crate) fn network(authority: &str, source: reqwest::Error) -> Self {
        Self::Network {
            authority: authority.to_owned(),
            source: source.without_url(),
        }
    }

    /// `authority` redirected with `status` to `location`.
    pub(crate) fn redirect(authority: String, status: u16, location: Option<&str>) -> Self {
        Self::Redirect {
            authority,
            status,
            location: location
                .and_then(|l| url::Url::parse(l).ok())
                .map(|url| url.origin().ascii_serialization()),
        }
    }

    /// The provider's problem, when it answered with one.
    pub fn problem(&self) -> Option<&Problem> {
        match self {
            Self::Problem(p) => Some(p),
            _ => None,
        }
    }

    /// The effective error code of a provider's answer (see
    /// [`Problem::effective_code`]).
    pub fn code(&self) -> Option<ErrorCode> {
        self.problem().and_then(Problem::effective_code)
    }
}

/// A provider's error answer: a problem details document (§2.6), or as
/// much of one as the response gave.
#[derive(Debug, Clone, PartialEq)]
pub struct Problem {
    /// The provider.
    pub authority: String,
    /// The HTTP status.
    pub status: u16,
    /// The `errorCode`, if the answer had one. A proxy's answer may not.
    pub error_code: Option<ErrorCode>,
    /// The `title`.
    pub title: Option<String>,
    /// The `detail`, for people.
    pub detail: Option<String>,
    /// The `Retry-After`, if any (§4.1.5, §4.5, §7.3).
    pub retry_after: Option<Duration>,
}

/// The parts of a problem details body (§2.6) this crate reads, each
/// optional: a body missing `type` or `status` still carries the
/// `errorCode` clients act on, and the status line gives the status.
#[derive(Debug, Default, serde::Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(crate) struct ProblemBody {
    pub error_code: Option<ErrorCode>,
    pub title: Option<String>,
    pub detail: Option<String>,
}

impl Problem {
    pub(crate) fn new(authority: &str, status: u16, details: Option<ProblemBody>) -> Self {
        let (error_code, title, detail) = match details {
            Some(d) => (d.error_code, d.title, d.detail),
            None => (None, None, None),
        };
        Self {
            authority: authority.to_owned(),
            status,
            error_code,
            title,
            detail,
            retry_after: None,
        }
    }

    /// A WebSocket command's `error` (§7.3) from `authority`, as the
    /// problem the same refusal over REST would be: its code, status and
    /// message, and `details.retryAfter` as the `Retry-After`.
    pub fn from_ws(authority: &str, error: &ofscp_core::ws::WsError) -> Self {
        let retry_after = error
            .details
            .as_ref()
            .and_then(|d| d.get("retryAfter"))
            .and_then(serde_json::Value::as_u64)
            .map(Duration::from_secs);
        Self {
            authority: authority.to_owned(),
            status: error.status,
            error_code: Some(error.code.clone()),
            title: None,
            detail: Some(error.message.clone()),
            retry_after,
        }
    }

    /// The code to act on (§2.6): the `errorCode` when it is one this
    /// version knows, otherwise the registry's code for the status (§7.3),
    /// as the spec requires when the code is missing or not recognised.
    /// `None` when neither is in the registry.
    pub fn effective_code(&self) -> Option<ErrorCode> {
        match &self.error_code {
            Some(code) if code.is_known() => Some(code.clone()),
            _ => code_for_status(self.status),
        }
    }

    /// Whether the provider refuses the request for what it asks: a `4xx`,
    /// but for `401` (a signature another provider could not check yet:
    /// home is the key's judge), `408` and `429`, which pass.
    pub fn is_refusal(&self) -> bool {
        (400..500).contains(&self.status) && ![401, 408, 429].contains(&self.status)
    }

    /// Whether the answer is `status` with `code` as its own `errorCode`,
    /// never one inferred from the status (§2.6). What makes a client
    /// forget something asks this: a proxy's answer has no code, and a
    /// code not known here may mean anything.
    pub fn says(&self, status: u16, code: &ErrorCode) -> bool {
        self.status == status && self.error_code.as_ref() == Some(code)
    }

    /// Whether the provider's federation policy refuses the caller's
    /// provider, and says so by name: `403` `federation_denied` (§7.3).
    pub fn is_federation_denied(&self) -> bool {
        self.says(403, &ErrorCode::FederationDenied)
    }

    /// Whether the effective code is `code`.
    pub fn is(&self, code: &ErrorCode) -> bool {
        self.effective_code().as_ref() == Some(code)
    }

    /// The provider's own words, made fit to show a person: its `detail`,
    /// or its `title` when the detail says nothing. A stranger wrote them,
    /// so line breaks and runs of spaces become one space, other control
    /// characters U+FFFD and bidi controls go (`plain_name`, §5.1.1), and
    /// they are cut to [`WORDS_MAX`] characters. `None` when neither says
    /// anything.
    pub fn words(&self) -> Option<String> {
        let said = |text: &Option<String>| {
            let text = text.as_deref()?.split_whitespace().collect::<Vec<_>>();
            let plain = postrinch_model::plain_name(&text.join(" "));
            (!plain.is_empty()).then_some(plain)
        };
        let words = said(&self.detail).or_else(|| said(&self.title))?;
        if words.chars().count() <= WORDS_MAX {
            return Some(words);
        }
        let cut: String = words.chars().take(WORDS_MAX - 1).collect();
        Some(format!("{}\u{2026}", cut.trim_end()))
    }
}

/// The most characters of a provider's own words shown: enough for a
/// sentence or two, not a page.
pub const WORDS_MAX: usize = 300;

/// The registry's general code for a status (§7.3).
fn code_for_status(status: u16) -> Option<ErrorCode> {
    Some(match status {
        400 => ErrorCode::BadRequest,
        401 => ErrorCode::Unauthorized,
        403 => ErrorCode::Forbidden,
        404 => ErrorCode::NotFound,
        409 => ErrorCode::Conflict,
        413 => ErrorCode::PayloadTooLarge,
        429 => ErrorCode::TooManyRequests,
        500 => ErrorCode::InternalError,
        503 => ErrorCode::ServiceUnavailable,
        _ => return None,
    })
}

/// As the person reads it: a refusal in the provider's own words, when it
/// gave any. What else there is (the status, the code) is for the log.
impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = self.words();
        if let Some(text) = text.as_ref().filter(|_| self.is_refusal()) {
            return write!(f, "{} refused: {text}", self.authority);
        }
        write!(f, "{} answered {}", self.authority, self.status)?;
        if let Some(code) = &self.error_code {
            write!(f, " {code}")?;
        }
        if let Some(text) = text {
            write!(f, ": {text}")?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn problem(status: u16, code: Option<&str>) -> Problem {
        Problem {
            error_code: code.map(ErrorCode::from),
            ..Problem::new("a.example", status, None)
        }
    }

    #[test]
    fn a_known_code_is_used_as_it_is() {
        let p = problem(403, Some("invite_required"));
        assert_eq!(p.effective_code(), Some(ErrorCode::InviteRequired));
        assert!(p.is(&ErrorCode::InviteRequired));
    }

    #[test]
    fn a_missing_or_unknown_code_falls_back_to_the_status() {
        assert_eq!(
            problem(503, None).effective_code(),
            Some(ErrorCode::ServiceUnavailable)
        );
        assert_eq!(
            problem(404, Some("gone_fishing")).effective_code(),
            Some(ErrorCode::NotFound)
        );
        assert_eq!(problem(418, None).effective_code(), None);
    }

    #[test]
    fn what_an_answer_says_is_never_inferred() {
        assert!(problem(404, Some("not_found")).says(404, &ErrorCode::NotFound));
        for (status, code) in [
            (404, None),
            (404, Some("gone_fishing")),
            (404, Some("forbidden")),
            (403, Some("not_found")),
        ] {
            let p = problem(status, code);
            assert!(!p.says(404, &ErrorCode::NotFound), "{status} {code:?}");
        }
    }

    #[test]
    fn federation_denied_is_told_by_its_own_code() {
        let denied = problem(403, Some("federation_denied"));
        assert!(denied.is_federation_denied());
        assert!(!denied.says(403, &ErrorCode::Forbidden));
        // A known code: never read as the status's `forbidden`.
        assert_eq!(denied.effective_code(), Some(ErrorCode::FederationDenied));
        assert!(!denied.is(&ErrorCode::Forbidden));
        for (status, code) in [
            (403, None),
            (403, Some("forbidden")),
            (404, Some("federation_denied")),
        ] {
            assert!(!problem(status, code).is_federation_denied());
        }
    }

    #[test]
    fn it_reads_well() {
        let mut p = problem(403, Some("forbidden"));
        p.detail = Some("Not permitted to post".into());
        assert_eq!(p.to_string(), "a.example refused: Not permitted to post");
    }

    #[test]
    fn a_refusal_without_words_and_a_failure_say_the_status() {
        let silent = problem(403, Some("forbidden"));
        assert_eq!(silent.to_string(), "a.example answered 403 forbidden");
        for (status, code) in [
            (401, "unauthorized"),
            (429, "too_many_requests"),
            (503, "service_unavailable"),
        ] {
            let mut p = problem(status, Some(code));
            p.detail = Some("Not now".into());
            assert!(!p.is_refusal());
            assert_eq!(
                p.to_string(),
                format!("a.example answered {status} {code}: Not now")
            );
        }
    }

    #[test]
    fn an_empty_detail_falls_back_to_the_title() {
        let mut p = problem(403, Some("forbidden"));
        p.title = Some("Not a member".into());
        for empty in ["", " \n "] {
            p.detail = Some(empty.into());
            assert_eq!(p.to_string(), "a.example refused: Not a member");
        }
        p.title = Some("".into());
        assert_eq!(p.to_string(), "a.example answered 403 forbidden");
    }

    #[test]
    fn the_providers_words_are_made_plain_and_short() {
        let mut p = problem(403, Some("forbidden"));
        p.detail = Some("Not\r\n  \u{202e}allowed\u{2069}\u{7}here".into());
        assert_eq!(p.words().as_deref(), Some("Not allowed\u{FFFD}here"));
        p.detail = Some("word ".repeat(200));
        let words = p.words().unwrap();
        assert!(words.chars().count() <= WORDS_MAX);
        assert!(words.ends_with("word\u{2026}"), "{words}");
        assert!(p.to_string().ends_with('\u{2026}'));
    }

    #[test]
    fn a_redirect_tells_no_path() {
        let to = |location| Error::redirect("a.example".into(), 308, location).to_string();
        let said = to(Some("https://b.example:8443/api/invites/s3cret/redeem"));
        assert!(said.contains("https://b.example:8443"), "{said}");
        for location in [
            "https://b.example/api/invites/s3cret/redeem",
            "/api/invites/s3cret/redeem",
            "//b.example/api/invites/s3cret/redeem",
        ] {
            assert!(!to(Some(location)).contains("s3cret"), "{location}");
        }
    }

    #[test]
    fn a_socket_error_is_the_problem_rest_would_give() {
        let error: ofscp_core::ws::WsError = serde_json::from_value(serde_json::json!({
            "code": "too_many_requests", "message": "slow down", "status": 429,
            "details": {"retryAfter": 7}
        }))
        .unwrap();
        let p = Problem::from_ws("host.example", &error);
        assert!(p.is(&ErrorCode::TooManyRequests));
        assert_eq!((p.status, p.authority.as_str()), (429, "host.example"));
        assert_eq!(p.retry_after, Some(Duration::from_secs(7)));
        assert_eq!(p.words().as_deref(), Some("slow down"));
    }
}
