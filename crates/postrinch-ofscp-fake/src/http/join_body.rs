//! The optional body of a join (§5.7, *Request body*).

use bytes::Bytes;
use ofscp_core::wire::JoinCreate;
use serde::de::IgnoredAny;

use crate::problem::{Outcome, Problem};

/// The longest message a join may carry, in characters. A provider sets
/// its own limit (§5.7); this is the one re-ofscp keeps.
const MAX_MESSAGE: usize = 500;

/// A join's body, known to be empty or JSON. Every join is refused for one
/// that is neither; what the JSON says matters only to a join that asks.
pub(super) struct JoinBody<'a>(Option<&'a str>);

impl<'a> JoinBody<'a> {
    /// Only a body of no bytes is none: white space is not JSON.
    pub(super) fn read(bytes: &'a Bytes) -> Outcome<Self> {
        if bytes.is_empty() {
            return Ok(Self(None));
        }
        let not_json = || Problem::bad_request("the join body is not JSON");
        let text = std::str::from_utf8(bytes).map_err(|_| not_json())?;
        serde_json::from_str::<IgnoredAny>(text).map_err(|_| not_json())?;
        Ok(Self(Some(text)))
    }

    /// The message it carries, when it matches the schema and is not too
    /// long.
    pub(super) fn message(self) -> Outcome<Option<String>> {
        let Some(text) = self.0 else {
            return Ok(None);
        };
        let JoinCreate { message } = serde_json::from_str(text)
            .map_err(|e| Problem::bad_request(format!("the body does not match: {e}")))?;
        if message
            .as_ref()
            .is_some_and(|m| m.chars().count() > MAX_MESSAGE)
        {
            return Err(Problem::bad_request(format!(
                "`message` is longer than {MAX_MESSAGE} characters"
            )));
        }
        Ok(message)
    }
}
