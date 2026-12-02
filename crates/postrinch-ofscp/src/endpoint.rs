//! Where a provider is: its canonical authority, and the URLs built from it.

use ofscp_core::{Actor, Authority};
use url::Url;

use crate::target;

/// The port of `https:` and `wss:`, left out of a canonical authority.
const DEFAULT_PORT: u16 = 443;

/// One provider, named by its canonical authority (§2.2). Its REST API is
/// at `https://{authority}/api/...` (§3.2) and its socket at
/// `wss://{authority}/api/ws` (§7.1). There is nothing else to configure:
/// the authority is also what requests to it are signed for (§4.4.2).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Endpoint {
    authority: Authority,
}

/// A URL could not be made for a provider, or not one whose target is
/// conforming (§4.4.2 *Targets*). Nothing is sent then.
#[derive(Debug, thiserror::Error)]
pub enum EndpointError {
    /// The URL does not parse.
    #[error("no URL for {authority}{path}: {source}")]
    Unparsable {
        /// The provider.
        authority: String,
        /// The path asked for.
        path: String,
        /// Why it does not parse.
        #[source]
        source: url::ParseError,
    },
    /// A path segment that is `.` or `..`, however spelled: URL parsing
    /// resolves it, so the request would name another resource, and no
    /// conforming target can carry it (§4.4.2). The path is left out, as
    /// it may hold a secret (an invite's token).
    #[error(
        "no request to {authority} can have a `.` or `..` path segment: \
         it would name another resource (§4.4.2)"
    )]
    DotSegment {
        /// The provider.
        authority: String,
    },
    /// A query that gives a parameter more than once (§2.5).
    #[error("a request to {authority} would give the query parameter {name:?} twice (§2.5)")]
    RepeatedParameter {
        /// The provider.
        authority: String,
        /// The parameter, as decoded.
        name: String,
    },
    /// Any other target that URL parsing would change, or one with a
    /// fragment (§4.4.2). The path is left out, as for a dot segment.
    #[error("URL parsing would change the target of a request to {authority} (§4.4.2)")]
    NotConforming {
        /// The provider.
        authority: String,
    },
}

impl Endpoint {
    /// The provider at `authority`.
    pub fn new(authority: Authority) -> Self {
        Self { authority }
    }

    /// An actor's home provider: the part of the handle after the `@`.
    pub fn home_of(actor: &Actor) -> Self {
        Self::new(actor.domain().clone())
    }

    /// The canonical authority.
    pub fn authority(&self) -> &Authority {
        &self.authority
    }

    /// The host, without the port.
    pub fn host(&self) -> &str {
        self.split().0
    }

    /// The TCP port: the one in the authority, or 443.
    pub fn port(&self) -> u16 {
        self.split().1
    }

    fn split(&self) -> (&str, u16) {
        let s = self.authority.as_str();
        match s.rsplit_once(':') {
            // A canonical authority's port is always valid digits.
            Some((host, port)) => (host, port.parse().unwrap_or(DEFAULT_PORT)),
            None => (s, DEFAULT_PORT),
        }
    }

    /// `https://{authority}{path}?{query}`, its target conforming
    /// (§4.4.2 *Targets*): what is sent, and signed, is exactly the `path`
    /// and `query` asked for. `path` starts with `/` and is already
    /// percent-encoded where it needs to be (see [`crate::http::path`]);
    /// the query's names and values are form-encoded here, `'` as `%27`.
    /// No query gives no `?`.
    ///
    /// Refused, before anything is sent: a `.` or `..` path segment
    /// ([`EndpointError::DotSegment`]), a parameter given twice
    /// ([`EndpointError::RepeatedParameter`]), and any other path that URL
    /// parsing would change ([`EndpointError::NotConforming`]).
    pub fn https<'q>(
        &self,
        path: &str,
        query: impl IntoIterator<Item = (&'q str, &'q str)>,
    ) -> Result<Url, EndpointError> {
        let authority = || self.authority.to_string();
        if target::has_dot_segment(path) {
            return Err(EndpointError::DotSegment {
                authority: authority(),
            });
        }
        let mut url = self.url("https", path)?;
        let mut query = query.into_iter().peekable();
        if query.peek().is_some() {
            url.query_pairs_mut().extend_pairs(query);
        }
        if let Some(name) = target::repeated_parameter(&url) {
            return Err(EndpointError::RepeatedParameter {
                authority: authority(),
                name,
            });
        }
        if !target::is_conforming(&self.authority, &url, path) {
            return Err(EndpointError::NotConforming {
                authority: authority(),
            });
        }
        Ok(url)
    }

    /// `wss://{authority}/api/ws` (§7.1).
    pub fn ws(&self) -> Result<Url, EndpointError> {
        self.url("wss", "/api/ws")
    }

    fn url(&self, scheme: &str, path: &str) -> Result<Url, EndpointError> {
        Url::parse(&format!("{scheme}://{}{path}", self.authority)).map_err(|source| {
            EndpointError::Unparsable {
                authority: self.authority.to_string(),
                path: path.to_owned(),
                source,
            }
        })
    }
}

impl From<Authority> for Endpoint {
    fn from(authority: Authority) -> Self {
        Self::new(authority)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn endpoint(s: &str) -> Endpoint {
        Endpoint::new(Authority::canonicalize(s).unwrap())
    }

    #[test]
    fn host_and_port_come_from_the_authority() {
        let e = endpoint("Social.Example");
        assert_eq!((e.host(), e.port()), ("social.example", 443));
        let e = endpoint("127.0.0.1:8443");
        assert_eq!((e.host(), e.port()), ("127.0.0.1", 8443));
    }

    #[test]
    fn urls_keep_the_port_and_the_path_as_given() {
        let e = endpoint("a.example:8443");
        assert_eq!(
            e.https("/api/users/alice%40b.example/profile", [])
                .unwrap()
                .as_str(),
            "https://a.example:8443/api/users/alice%40b.example/profile"
        );
        assert_eq!(e.ws().unwrap().as_str(), "wss://a.example:8443/api/ws");
        assert_eq!(
            endpoint("a.example").https("/api/me", []).unwrap().as_str(),
            "https://a.example/api/me"
        );
    }

    #[test]
    fn a_query_is_form_encoded_as_url_parsing_leaves_it() {
        let url = endpoint("a.example")
            .https(
                "/api/discover",
                [("cursor", "it's ^{a b}#&=+%"), ("limit", "5")],
            )
            .unwrap();
        let query = "cursor=it%27s+%5E%7Ba+b%7D%23%26%3D%2B%25&limit=5";
        assert_eq!(url.query(), Some(query));
        assert_eq!(
            url.as_str(),
            format!("https://a.example/api/discover?{query}")
        );
    }

    #[test]
    fn a_dot_segment_is_refused_however_spelled() {
        let e = endpoint("a.example");
        for path in [
            "/api/dms/d/messages/m/reactions/.",
            "/api/dms/d/messages/m/reactions/..",
            "/api/dms/d/messages/m/reactions/%2E%2e",
        ] {
            assert!(
                matches!(e.https(path, []), Err(EndpointError::DotSegment { .. })),
                "{path}"
            );
        }
    }

    #[test]
    fn a_parameter_given_twice_is_refused() {
        let refused = endpoint("a.example").https("/api/x", [("limit", "5"), ("limit", "9")]);
        assert!(matches!(
            refused,
            Err(EndpointError::RepeatedParameter { name, .. }) if name == "limit"
        ));
    }

    #[test]
    fn a_path_that_parsing_changes_is_refused() {
        let e = endpoint("a.example");
        for path in [
            "/api/x{y}",
            "/api/x\\y",
            "/api/x#y",
            "/api/x?y=1",
            "/api/x^",
        ] {
            assert!(
                matches!(e.https(path, []), Err(EndpointError::NotConforming { .. })),
                "{path}"
            );
        }
    }

    #[test]
    fn an_actors_home_is_its_domain() {
        let actor = Actor::canonicalize("alice@A.example").unwrap();
        assert_eq!(Endpoint::home_of(&actor), endpoint("a.example"));
    }
}
