//! Request paths and paging parameters.
//!
//! A signature covers the path and query exactly as sent (§4.4.2), so they
//! are built here once, percent-encoded, and the signer reads them back
//! from the URL that is sent.

use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};

/// Everything but RFC 3986's unreserved characters is encoded in a path
/// segment: an id, a handle (`alice@b.example`) or an object URI.
const SEGMENT: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');

/// `template` with each `{}` replaced by the next of `segments`,
/// percent-encoded. A segment that is `.` or `..` stays as it is: no
/// encoding keeps URL parsing from resolving it, so the request is refused
/// when its URL is made ([`EndpointError::DotSegment`]), before anything
/// is sent (§4.4.2 *Targets*).
///
/// [`EndpointError::DotSegment`]: crate::EndpointError::DotSegment
pub fn path(template: &str, segments: &[&str]) -> String {
    let mut out = String::with_capacity(template.len() + 16 * segments.len());
    let mut parts = template.split("{}");
    out.push_str(parts.next().unwrap_or_default());
    let mut segments = segments.iter();
    for part in parts {
        let segment = segments.next().expect("a segment for every {} in the path");
        out.extend(utf8_percent_encode(segment, SEGMENT));
        out.push_str(part);
    }
    debug_assert!(
        segments.next().is_none(),
        "more segments than {{}} in {template}"
    );
    out
}

/// Which way to page (§7.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// Newest first (the default).
    Backward,
    /// Oldest first.
    Forward,
}

impl Direction {
    fn as_str(self) -> &'static str {
        match self {
            Self::Backward => "backward",
            Self::Forward => "forward",
        }
    }
}

/// The paging parameters of a paged endpoint (§7.2). Left empty, the
/// provider's defaults apply: backward, 50 items.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PageRequest {
    /// Continue from this cursor (a `nextCursor` or `prevCursor` the same
    /// endpoint gave).
    pub cursor: Option<String>,
    /// Which way.
    pub direction: Option<Direction>,
    /// How many, at most (the provider clamps it to 100).
    pub limit: Option<u32>,
}

impl PageRequest {
    /// The newest page.
    pub fn newest() -> Self {
        Self::default()
    }

    /// The page after `cursor`, going `direction`.
    pub fn after(cursor: impl Into<String>, direction: Direction) -> Self {
        Self {
            cursor: Some(cursor.into()),
            direction: Some(direction),
            limit: None,
        }
    }

    /// With at most `limit` items.
    pub fn limit(mut self, limit: u32) -> Self {
        self.limit = Some(limit);
        self
    }

    /// As query pairs.
    pub(crate) fn query(&self) -> Query {
        let mut q = Query::new();
        q.opt("cursor", self.cursor.as_deref());
        q.opt("direction", self.direction.map(Direction::as_str));
        q.opt("limit", self.limit.map(|l| l.to_string()).as_deref());
        q
    }
}

/// A query string, as `name=value` pairs in the order given.
///
/// Each parameter is one of two kinds (§2.5 *Repeated query parameters*).
/// One the specification defines for the endpoint ([`Query::with`],
/// [`Query::opt`]) may be given only once: a provider answers a repeat
/// `400`, so a request giving one twice is refused when its URL is made
/// ([`EndpointError::RepeatedParameter`]), before anything is sent. One a
/// provider defines itself ([`Query::repeatable`]) may be given any
/// number of times.
///
/// [`EndpointError::RepeatedParameter`]: crate::EndpointError::RepeatedParameter
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Query(Vec<Param>);

/// One `name=value` pair of a [`Query`], and whether the specification
/// defines it for the endpoint.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Param {
    name: &'static str,
    value: String,
    defined: bool,
}

impl Query {
    /// No parameters.
    pub fn new() -> Self {
        Self::default()
    }

    /// With `name=value`, a parameter the specification defines for the
    /// endpoint: it may be given only once.
    pub fn with(mut self, name: &'static str, value: impl Into<String>) -> Self {
        self.push(name, value.into(), true);
        self
    }

    /// Add `name=value` when there is a value: a parameter the
    /// specification defines for the endpoint, as [`Query::with`].
    pub fn opt(&mut self, name: &'static str, value: Option<&str>) {
        if let Some(value) = value {
            self.push(name, value.to_owned(), true);
        }
    }

    /// With `name=value`, a parameter the provider defines itself, which
    /// may be given more than once (§2.5). The provider must give its
    /// occurrences a meaning that does not depend on their order, since
    /// the signature sorts the query's pairs. A name also given with
    /// [`Query::with`] or [`Query::opt`] is one the specification
    /// defines, and may still be given only once.
    pub fn repeatable(mut self, name: &'static str, value: impl Into<String>) -> Self {
        self.push(name, value.into(), false);
        self
    }

    /// Add all of `other`.
    pub fn extend(mut self, other: Query) -> Self {
        self.0.extend(other.0);
        self
    }

    fn push(&mut self, name: &'static str, value: String, defined: bool) {
        self.0.push(Param {
            name,
            value,
            defined,
        });
    }

    /// The pairs, in the order given.
    pub(crate) fn pairs(&self) -> impl Iterator<Item = (&'static str, &str)> {
        self.0.iter().map(|p| (p.name, p.value.as_str()))
    }

    /// Whether `name` was given as a parameter the specification defines
    /// for the endpoint. Names are compared as given: the form-urlencoded
    /// parser decodes each name the URL carries back to the one given.
    pub(crate) fn is_defined(&self, name: &str) -> bool {
        self.0.iter().any(|p| p.defined && p.name == name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segments_are_encoded() {
        assert_eq!(
            path("/api/users/{}/profile", &["alice@b.example"]),
            "/api/users/alice%40b.example/profile"
        );
        assert_eq!(
            path(
                "/api/me/follows/{}",
                &["ofscp://b.example/groups/g/channels/c"]
            ),
            "/api/me/follows/ofscp%3A%2F%2Fb.example%2Fgroups%2Fg%2Fchannels%2Fc"
        );
        assert_eq!(
            path(
                "/api/groups/{}/channels/{}/messages",
                &["grp_1", "chn-2.x~"]
            ),
            "/api/groups/grp_1/channels/chn-2.x~/messages"
        );
        assert_eq!(path("/api/me", &[]), "/api/me");
    }

    #[test]
    fn what_url_parsing_would_rewrite_is_encoded() {
        // `^` must go as `%5E` (§4.4.2); `\` would become `/`, and `{`,
        // `}`, `` ` ``, `?`, `#` and `%` would change or end the path.
        assert_eq!(
            path("/reactions/{}", &["^'{}`\\?#% "]),
            "/reactions/%5E%27%7B%7D%60%5C%3F%23%25%20"
        );
        assert_eq!(path("/reactions/{}", &["%2e"]), "/reactions/%252e");
    }

    #[test]
    fn paging_becomes_a_query() {
        let q = PageRequest::after("abc", Direction::Forward)
            .limit(20)
            .query();
        assert_eq!(
            q.pairs().collect::<Vec<_>>(),
            [("cursor", "abc"), ("direction", "forward"), ("limit", "20")]
        );
        for name in ["cursor", "direction", "limit"] {
            assert!(q.is_defined(name), "{name}");
        }
        assert_eq!(PageRequest::newest().query().pairs().count(), 0);
    }

    #[test]
    fn only_a_parameter_given_with_or_opt_is_defined() {
        let mut q = Query::new().with("limit", "5").repeatable("tag", "a");
        q.opt("cursor", Some("c"));
        q.opt("type", None);
        assert!(q.is_defined("limit") && q.is_defined("cursor"));
        assert!(!q.is_defined("tag") && !q.is_defined("type"));
        // Given both ways, it is still the specification's parameter.
        assert!(q.repeatable("limit", "9").is_defined("limit"));
    }
}
