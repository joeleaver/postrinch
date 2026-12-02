//! What came of sending one change, and what a failure means for it.

use std::time::Duration;

use postrinch_ofscp::Error;

use crate::{SocialError, SocialResult};

/// What came of one queued change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Outcome {
    /// Its provider has it: it leaves the outbox.
    Done,
    /// It failed for now (the provider could not be reached, or failed):
    /// tried again later, no sooner than `retry_after` when the provider
    /// gave one, and the changes after it in its place wait.
    Again {
        error: String,
        retry_after: Option<Duration>,
    },
    /// Its provider refused it for good (it is not permitted, or names
    /// what is no longer there): kept for the person to give up, and
    /// holding back nothing, since sending it again would be refused
    /// again.
    Refused(String),
    /// It cannot go yet, and is not tried: it carries files still to be
    /// uploaded. The changes after it in its place wait for it.
    Waiting,
    /// A file it carries could not be uploaded for now: tried again
    /// later, as [`Self::Again`] is, but it was not sent, so it is not
    /// counted as an attempt and can still be taken back.
    NotUploaded {
        error: String,
        retry_after: Option<Duration>,
    },
    /// Not a change this engine sends yet (notices settings):
    /// it stays queued and untried, holding back nothing.
    NotSentHere,
}

impl Outcome {
    /// Whether the changes after this one in its place must wait.
    pub(crate) fn holds_back(&self) -> bool {
        matches!(
            self,
            Self::Again { .. } | Self::NotUploaded { .. } | Self::Waiting
        )
    }
}

/// What a failed request (or upload) means for the change it is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Failure {
    /// Refused for good: asking again would be refused again.
    Refused(String),
    /// Failed for now: tried again later, no sooner than `retry_after`
    /// when the provider gave one.
    Again {
        error: String,
        retry_after: Option<Duration>,
    },
}

impl From<Failure> for Outcome {
    fn from(failure: Failure) -> Self {
        match failure {
            Failure::Refused(error) => Outcome::Refused(error),
            Failure::Again { error, retry_after } => Outcome::Again { error, retry_after },
        }
    }
}

/// What `error`, the failure of a request carrying a change, means for
/// it; an error that is the engine's or the account's (the account can no
/// longer sign, the store failed) is given back instead.
pub(crate) fn failure_of(error: SocialError) -> SocialResult<Failure> {
    // The person is told in plain words; the log keeps what was answered.
    match &error {
        SocialError::Transport(_) | SocialError::Socket(_) => {
            tracing::info!(%error, "a provider did not take a change");
        }
        _ => return Err(error),
    }
    // A change tried again is tried again by Postrinch: the person is not
    // told to.
    let again = crate::said_retried(&error);
    match error {
        SocialError::Transport(error) if is_refusal(&error) => {
            Ok(Failure::Refused(crate::said_of(&error)))
        }
        SocialError::Transport(error) => Ok(Failure::Again {
            retry_after: error.problem().and_then(|p| p.retry_after),
            error: again,
        }),
        _ => Ok(Failure::Again {
            error: again,
            retry_after: None,
        }),
    }
}

/// [`failure_of`], as the outcome of a change; an error that is the
/// engine's or the account's ends the pass.
pub(crate) fn outcome_of(error: SocialError) -> SocialResult<Outcome> {
    failure_of(error).map(Outcome::from)
}

/// Whether `error` is the provider refusing the request for what it asks:
/// an answer that is one ([`postrinch_ofscp::Problem::is_refusal`]; home's
/// `401` marks the account before this is asked). A request
/// that could not even be made (a body that does not encode, a file to
/// upload that is gone or may not be read) would fail the same way every
/// time; a file that failed to read otherwise (a drive not mounted yet)
/// may read later.
pub(crate) fn is_refusal(error: &Error) -> bool {
    match error {
        Error::Problem(problem) => problem.is_refusal(),
        Error::Encode(_) | Error::Sign(_) | Error::Endpoint(_) | Error::InvalidUpload(_) => true,
        Error::Read { source, .. } => is_gone(source),
        _ => false,
    }
}

/// Whether a file failed to read because it is not there, or not one this
/// account may read: no retry will read it.
pub(crate) fn is_gone(error: &std::io::Error) -> bool {
    use std::io::ErrorKind::{IsADirectory, NotFound, PermissionDenied};
    matches!(error.kind(), NotFound | PermissionDenied | IsADirectory)
}

/// Whether `error` is a `404`: what the change is about is not there.
pub(crate) fn is_not_found(error: &SocialError) -> bool {
    matches!(error, SocialError::Transport(Error::Problem(p)) if p.status == 404)
}

#[cfg(test)]
mod tests {
    use super::*;
    use postrinch_ofscp::Problem;

    fn problem(status: u16, retry_after: Option<Duration>) -> SocialError {
        SocialError::Transport(Error::Problem(Box::new(Problem {
            authority: "groups.example".into(),
            status,
            error_code: None,
            title: None,
            detail: None,
            retry_after,
        })))
    }

    #[test]
    fn a_client_error_is_a_refusal_but_for_those_that_pass() {
        for status in [400, 403, 404, 409, 413, 422] {
            assert!(matches!(
                outcome_of(problem(status, None)),
                Ok(Outcome::Refused(_))
            ));
        }
        for status in [401, 408, 429, 500, 503] {
            assert!(matches!(
                outcome_of(problem(status, None)),
                Ok(Outcome::Again { .. })
            ));
        }
    }

    #[test]
    fn a_file_gone_is_a_refusal_but_one_that_failed_to_read_is_tried_again() {
        let read = |kind: std::io::ErrorKind| {
            SocialError::Transport(Error::Read {
                path: "/home/ada/cat.png".into(),
                source: std::io::Error::from(kind),
            })
        };
        use std::io::ErrorKind::{Interrupted, IsADirectory, NotFound, PermissionDenied, TimedOut};
        for kind in [NotFound, PermissionDenied, IsADirectory] {
            assert!(matches!(outcome_of(read(kind)), Ok(Outcome::Refused(_))));
        }
        for kind in [TimedOut, Interrupted] {
            assert!(matches!(outcome_of(read(kind)), Ok(Outcome::Again { .. })));
        }
    }

    #[test]
    fn a_failure_keeps_the_wait_its_provider_asks_for() {
        let wait = Some(Duration::from_secs(7));
        let Ok(Outcome::Again { retry_after, .. }) = outcome_of(problem(503, wait)) else {
            panic!("a 503 is tried again");
        };
        assert_eq!(retry_after, wait);
    }

    #[test]
    fn the_accounts_own_trouble_ends_the_pass() {
        let unusable = SocialError::NoAccount("ada@groups.example".into());
        assert!(outcome_of(unusable).is_err());
        assert!(is_not_found(&problem(404, None)));
        assert!(!is_not_found(&problem(410, None)));
    }
}
