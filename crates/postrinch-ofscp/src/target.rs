//! Conforming request targets (§4.4.2 *Targets*, §2.5 *Repeated query
//! parameters*).
//!
//! A signed request's target (its path and query) must be one that URL
//! parsing (the URL Standard's, which [`url::Url`] implements) leaves
//! unchanged, with no fragment: then the signer, the provider and anything
//! between them all see the same target, and a provider refuses any other
//! with `400 bad_request` before it checks the signature. The URL is built
//! with the parser and the signature is made over the parsed URL, so what
//! is signed is what is sent; these checks make sure that is also the
//! target the caller asked for, judged by ofscp-core's own
//! [`target::is_conforming`].

use std::collections::HashSet;

use ofscp_core::Authority;
use ofscp_core::signing::target;
use percent_encoding::percent_decode_str;
use url::Url;

/// Whether `path` has a segment that URL parsing takes as `.` or `..`:
/// either spelled out, or with a dot percent-encoded as `%2e` or `%2E`.
/// Parsing resolves such a segment, so the request would name another
/// resource; no conforming target can carry one (§4.4.2), so a value
/// such as a reaction `key` of `..` can never be sent in a path.
pub(crate) fn has_dot_segment(path: &str) -> bool {
    path.split('/').any(|segment| {
        let decoded = percent_decode_str(segment).collect::<Vec<u8>>();
        decoded == b"." || decoded == b".."
    })
}

/// The first query parameter name that `url` gives more than once and
/// that `defined` says the specification defines for the endpoint, the
/// names compared as the `application/x-www-form-urlencoded` parser
/// decodes them (§2.5): so `limit` and `%6Cimit` are the same name. A
/// provider answers such a repeat `400`; a parameter it defines itself
/// may repeat.
pub(crate) fn repeated_parameter(url: &Url, defined: impl Fn(&str) -> bool) -> Option<String> {
    let mut seen = HashSet::new();
    url.query_pairs()
        .map(|(name, _)| name)
        .find(|name| !seen.insert(name.clone()) && defined(name))
        .map(|name| name.into_owned())
}

/// Whether `url`, built from `path`, has a conforming target that is the
/// one asked for: its path is `path` exactly, and its target (path and
/// query) is one ofscp-core finds conforming: no fragment, and parsing
/// leaves it as it is.
pub(crate) fn is_conforming(authority: &Authority, url: &Url, path: &str) -> bool {
    if url.path() != path || url.fragment().is_some() {
        return false;
    }
    let target = match url.query() {
        Some(query) => format!("{path}?{query}"),
        None => path.to_owned(),
    };
    target::is_conforming(authority, &target)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dot_segments_are_found_however_spelled() {
        for path in [
            "/api/x/reactions/.",
            "/api/x/reactions/..",
            "/api/x/reactions/%2e",
            "/api/x/reactions/%2E%2e",
            "/api/x/reactions/.%2E",
            "/api/x/./reactions",
            "/api/x/../y",
        ] {
            assert!(has_dot_segment(path), "{path}");
        }
        for path in [
            "/api/x/reactions/...",
            "/api/x/reactions/%252e",
            "/api/x/reactions/.a",
            "/api/x/reactions/a.",
            "/api/x/reactions/%F0%9F%91%8D",
            "/api/me",
            "/",
        ] {
            assert!(!has_dot_segment(path), "{path}");
        }
    }

    #[test]
    fn a_repeated_name_is_found_after_decoding() {
        let url = |s| Url::parse(s).unwrap();
        let all = |_: &str| true;
        assert_eq!(
            repeated_parameter(&url("https://a.example/x?limit=5&%6Cimit=9"), all),
            Some("limit".into())
        );
        assert_eq!(
            repeated_parameter(&url("https://a.example/x?cursor=a&limit=2&cursor"), all),
            Some("cursor".into())
        );
        assert_eq!(
            repeated_parameter(&url("https://a.example/x?cursor=a&limit=2"), all),
            None
        );
        assert_eq!(repeated_parameter(&url("https://a.example/x"), all), None);
    }

    #[test]
    fn only_a_defined_parameter_may_not_repeat() {
        let url = Url::parse("https://a.example/x?tag=a&limit=5&tag=b&limit=9").unwrap();
        let defined = |name: &str| name == "limit";
        assert_eq!(repeated_parameter(&url, defined), Some("limit".into()));
        let tags = Url::parse("https://a.example/x?tag=a&limit=5&%74ag=b").unwrap();
        assert_eq!(repeated_parameter(&tags, defined), None);
    }

    #[test]
    fn a_rewritten_target_or_a_fragment_does_not_conform() {
        let authority = Authority::canonicalize("a.example").unwrap();
        let at = |s| Url::parse(&format!("https://a.example{s}")).unwrap();
        let conforms = |url: &Url, path| is_conforming(&authority, url, path);
        assert!(conforms(&at("/api/x%5E?q=%27"), "/api/x%5E"));
        // Parsing removes the dot segment, or encodes what it may not leave.
        assert!(!conforms(&at("/api/x/../y"), "/api/x/../y"));
        assert!(!conforms(&at("/api/x{y}"), "/api/x{y}"));
        assert!(!conforms(&at("/api/x\\y"), "/api/x\\y"));
        assert!(!conforms(&at("/api/x^"), "/api/x^"));
        // In a query, `^` is left, and `'` is encoded as `%27`: the query
        // the parser makes conforms, one written with a bare `'` does not.
        assert!(conforms(&at("/api/x?q=^"), "/api/x"));
        assert_eq!(at("/api/x?q='").query(), Some("q=%27"));
        assert!(!target::is_conforming(&authority, "/api/x?q='"));
        // A `?` or `#` in the path given ends the path.
        assert!(!conforms(&at("/api/x?y"), "/api/x?y"));
        assert!(!conforms(&at("/api/x#y"), "/api/x#y"));
        let mut fragment = at("/api/x");
        fragment.set_fragment(Some("y"));
        assert!(!conforms(&fragment, "/api/x"));
    }
}
