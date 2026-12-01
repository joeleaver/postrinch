//! Conforming request targets (§4.4.2 *Targets*, §2.5 *Repeated query
//! parameters*).
//!
//! A signed request's target (its path and query) must be one that URL
//! parsing (the URL Standard's, which [`url::Url`] implements) leaves
//! unchanged, with no fragment: then the signer, the provider and anything
//! between them all see the same target. The URL is built with the parser
//! and the signature is made over the parsed URL, so what is signed is what
//! is sent; these checks make sure that is also the target the caller
//! asked for.

use std::collections::HashSet;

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

/// The first query parameter name that `url` gives more than once, the
/// names compared as the `application/x-www-form-urlencoded` parser
/// decodes them (§2.5): so `limit` and `%6Cimit` are the same name.
pub(crate) fn repeated_parameter(url: &Url) -> Option<String> {
    let mut seen = HashSet::new();
    url.query_pairs()
        .map(|(name, _)| name)
        .find(|name| !seen.insert(name.clone()))
        .map(|name| name.into_owned())
}

/// Whether `url`, built from `path`, has a conforming target that is the
/// one asked for: its path is `path` exactly, it has no fragment, and
/// parsing its serialization again changes neither its path nor its query.
///
/// A `^` in the path does not conform either. The current URL Standard
/// percent-encodes it there, but [`url`] follows an older one that leaves
/// it, so parsing alone would let it through; §4.4.2 says to send it as
/// `%5E` for that very reason.
pub(crate) fn is_conforming(url: &Url, path: &str) -> bool {
    if url.path() != path || url.fragment().is_some() || path.contains('^') {
        return false;
    }
    Url::parse(url.as_str())
        .is_ok_and(|again| again.path() == url.path() && again.query() == url.query())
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
        assert_eq!(
            repeated_parameter(&url("https://a.example/x?limit=5&%6Cimit=9")),
            Some("limit".into())
        );
        assert_eq!(
            repeated_parameter(&url("https://a.example/x?cursor=a&limit=2&cursor")),
            Some("cursor".into())
        );
        assert_eq!(
            repeated_parameter(&url("https://a.example/x?cursor=a&limit=2")),
            None
        );
        assert_eq!(repeated_parameter(&url("https://a.example/x")), None);
    }

    #[test]
    fn a_rewritten_path_or_a_fragment_does_not_conform() {
        let at = |s| Url::parse(&format!("https://a.example{s}")).unwrap();
        assert!(is_conforming(&at("/api/x%5E?q=%27"), "/api/x%5E"));
        // Parsing removes the dot segment, or encodes what it may not leave.
        assert!(!is_conforming(&at("/api/x/../y"), "/api/x/../y"));
        assert!(!is_conforming(&at("/api/x{y}"), "/api/x{y}"));
        assert!(!is_conforming(&at("/api/x\\y"), "/api/x\\y"));
        // `url` leaves a `^` in a path; the current standard does not.
        assert_eq!(at("/api/x^").path(), "/api/x^");
        assert!(!is_conforming(&at("/api/x^"), "/api/x^"));
        // In a query, `^` is left by both, and `'` is encoded by both.
        assert!(is_conforming(&at("/api/x?q=^"), "/api/x"));
        // A `?` or `#` in the path given ends the path.
        assert!(!is_conforming(&at("/api/x?y"), "/api/x?y"));
        assert!(!is_conforming(&at("/api/x#y"), "/api/x#y"));
    }
}
