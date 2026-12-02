//! A request's query parameters, read as §2.5 says: a parameter an
//! endpoint defines and finds more than once is a `400`, the names
//! compared as the `application/x-www-form-urlencoded` parser decodes them
//! (so `limit` and `%6Cimit` are one name). A parameter the endpoint does
//! not read is ignored, repeated or not: only [`Params::one`] refuses.

use std::convert::Infallible;

use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use url::form_urlencoded;

use crate::problem::{Outcome, Problem};
use crate::state::timeline::PageQuery;

/// Every `name=value` pair of the query, decoded, in order.
#[derive(Debug, Default)]
pub(crate) struct Params(Vec<(String, String)>);

impl Params {
    /// Parse `query` (without its `?`).
    pub(crate) fn parse(query: &str) -> Self {
        Self(
            form_urlencoded::parse(query.as_bytes())
                .into_owned()
                .collect(),
        )
    }

    /// The value of `name`, a parameter the endpoint defines: `None` when
    /// absent, a `400` when given more than once (§2.5).
    pub(crate) fn one(&self, name: &str) -> Outcome<Option<&str>> {
        let mut values = self.0.iter().filter(|(n, _)| n == name);
        let first = values.next().map(|(_, v)| v.as_str());
        if values.next().is_some() {
            return Err(Problem::bad_request(format!(
                "the query parameter {name:?} is given more than once"
            )));
        }
        Ok(first)
    }

    /// `cursor`, when given and not empty.
    pub(crate) fn cursor(&self) -> Outcome<Option<String>> {
        Ok(self
            .one("cursor")?
            .filter(|c| !c.is_empty())
            .map(str::to_owned))
    }

    /// `limit`, read as leniently as §7.2 asks: a bad one is the default,
    /// and it is clamped to 100.
    pub(crate) fn limit(&self, default_limit: usize) -> Outcome<usize> {
        Ok(self
            .one("limit")?
            .and_then(|l| l.trim().parse::<f64>().ok())
            .filter(|l| l.is_finite() && *l >= 1.0)
            .map_or(default_limit, |l| l.floor().min(100.0) as usize))
    }

    /// The paging parameters of §7.2: `cursor`, `limit` and `direction`
    /// (an unknown one is `backward`).
    pub(crate) fn page(&self, default_limit: usize) -> Outcome<PageQuery> {
        Ok(PageQuery {
            cursor: self.cursor()?,
            forward: self.one("direction")? == Some("forward"),
            limit: self.limit(default_limit)?,
        })
    }
}

impl<S: Send + Sync> FromRequestParts<S> for Params {
    type Rejection = Infallible;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Infallible> {
        Ok(Self::parse(parts.uri.query().unwrap_or_default()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_defined_parameter_given_twice_is_refused_after_decoding() {
        let params = Params::parse("limit=5&%6Cimit=9&x=1&x=2");
        assert!(params.one("limit").is_err());
        assert!(params.page(50).is_err());
        // One the endpoint does not read may repeat.
        assert!(Params::parse("x=1&x=2&limit=5").page(50).is_ok());
    }

    #[test]
    fn paging_is_read_leniently() {
        let page = Params::parse("cursor=abc&direction=forward&limit=500")
            .page(50)
            .unwrap();
        assert_eq!(page.cursor.as_deref(), Some("abc"));
        assert!(page.forward);
        assert_eq!(page.limit, 100);
        let page = Params::parse("cursor=&direction=up&limit=x")
            .page(50)
            .unwrap();
        assert_eq!((page.cursor, page.forward, page.limit), (None, false, 50));
    }
}
