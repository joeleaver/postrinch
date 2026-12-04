//! Walking a paged list (§7.2) to its end.

use std::collections::HashSet;

use postrinch_ofscp::http::{Direction, PageRequest};
use postrinch_ofscp::ofscp_core::wire::Paged;

use crate::{SocialError, SocialResult};

/// The page after `page`, if `found` says there is one. A provider that
/// gives back the cursor it was asked with has no more.
///
/// Walks through a place's messages take that differently: there a
/// cursor given again fails the walk ([`Walked`]), as taking it for the end
/// would take history short of its beginning for all of it.
pub(crate) fn next_page<T>(found: &Paged<T>, page: &PageRequest) -> Option<PageRequest> {
    let cursor = found.page.next_cursor.as_ref()?;
    if page.cursor.as_ref() == Some(cursor) {
        return None;
    }
    Some(PageRequest::after(cursor.clone(), Direction::Backward))
}

/// The most messages a walk through a place's messages asks a page for:
/// the most §7.2 lets a provider cap a page at. Asked for, a page holds as
/// many as the provider gives, not its default (which may be far fewer),
/// so [`MAX_WALK_PAGES`] of them go as far back as they say.
pub(crate) const PAGE_LIMIT: u32 = 100;

/// The most pages one walk through a place's messages, or a group's
/// member list, follows: far more than any history or group fills at the
/// page sizes providers give (§7.2 lets them cap a page at 100), so a walk
/// past it has no end in sight. A walk through messages asks for
/// [`PAGE_LIMIT`] a page, so this is of pages that size, not of a
/// provider's default.
pub(crate) const MAX_WALK_PAGES: usize = 2_000;

/// The cursors a walk through a place's messages (or a group's member
/// list) followed, to an end the provider gives. A cursor given again goes
/// round in a circle, and pages past the most there may be go on for ever:
/// neither is where the place's history (or the list) ends, and taking it
/// for that would lose what is below (or say the person is not in the
/// group), so the walk fails ([`SocialError::EndlessPages`]) instead of
/// going on or stopping there.
pub(crate) struct Walked<'a> {
    provider: &'a str,
    place: &'a str,
    followed: HashSet<String>,
    most: usize,
}

impl<'a> Walked<'a> {
    /// A walk through `place`'s pages at `provider`, following at most
    /// `most` cursors.
    pub(crate) fn new(provider: &'a str, place: &'a str, most: usize) -> Self {
        Self {
            provider,
            place,
            followed: HashSet::new(),
            most,
        }
    }

    /// Whether `cursor` was followed already.
    pub(crate) fn followed(&self, cursor: &str) -> bool {
        self.followed.contains(cursor)
    }

    /// Follow `cursor`, a page's next: an error if it was followed
    /// already, or if as many were as there may be.
    pub(crate) fn follow(&mut self, cursor: &str) -> SocialResult<()> {
        if self.followed(cursor) {
            return Err(self.endless(CAME_BACK));
        }
        if self.followed.len() >= self.most {
            let why = format!("they went on past {} pages", self.most);
            return Err(self.endless(&why));
        }
        self.followed.insert(cursor.to_owned());
        Ok(())
    }

    fn endless(&self, why: &str) -> SocialError {
        endless(self.provider, self.place, why)
    }
}

/// `provider`'s pages of `place` have no end, for the reason `why`.
pub(crate) fn endless(provider: &str, place: &str, why: &str) -> SocialError {
    SocialError::EndlessPages {
        provider: provider.to_owned(),
        place: place.to_owned(),
        why: why.to_owned(),
    }
}

/// Why a walk that was given a cursor again fails.
pub(crate) const CAME_BACK: &str = "a cursor came back";

#[cfg(test)]
mod tests {
    use super::*;

    fn is_endless(result: SocialResult<()>) -> bool {
        matches!(result, Err(SocialError::EndlessPages { .. }))
    }

    #[test]
    fn a_cursor_followed_again_goes_round() {
        let mut walk = Walked::new("p.example", "place", 10);
        walk.follow("a").unwrap();
        walk.follow("b").unwrap();
        assert!(walk.followed("a") && !walk.followed("c"));
        assert!(is_endless(walk.follow("a")));
    }

    #[test]
    fn a_walk_past_the_most_pages_has_no_end() {
        let mut walk = Walked::new("p.example", "place", 2);
        walk.follow("a").unwrap();
        walk.follow("b").unwrap();
        let error = walk.follow("c").unwrap_err();
        assert!(error.to_string().contains("past 2 pages"), "{error}");
        assert!(!error.worth_retrying());
    }
}
