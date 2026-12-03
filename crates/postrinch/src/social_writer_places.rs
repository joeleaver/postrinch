//! Where a post being written may go (the authoring mockup's "Where it
//! goes"): ▾ lists only the places where their account may start a thread
//! of the kind being written, across accounts (§5.2.1, the commands'
//! `may_post`), and switching Article and Memo keeps the place when it
//! takes the other kind too.

use postrinch_commands::SocialPlaceInfo;
use postrinch_store::{ContentKind, PlaceRef};

use crate::social_stream_load::place_label;
use crate::social_ui::{is_place, place_ref};

/// The kinds the editor writes, the first preferred.
pub const POST_KINDS: [ContentKind; 2] = [ContentKind::Article, ContentKind::Memo];

/// The places of `places` where their account may post a `kind`.
pub fn places_for(places: &[SocialPlaceInfo], kind: ContentKind) -> Vec<SocialPlaceInfo> {
    places
        .iter()
        .filter(|p| p.may_post.contains(&kind))
        .cloned()
        .collect()
}

/// Whether `place`, among `places`, takes a `kind`.
pub fn takes(places: &[SocialPlaceInfo], place: &PlaceRef, kind: ContentKind) -> bool {
    places
        .iter()
        .any(|p| is_place(p, place) && p.may_post.contains(&kind))
}

/// Whether a view of `places` offers New post: one of them takes memos or
/// articles.
pub fn writes_posts(places: &[SocialPlaceInfo]) -> bool {
    places
        .iter()
        .any(|p| POST_KINDS.iter().any(|k| p.may_post.contains(k)))
}

/// What New post in a view of `places` writes, and where, with `tab` the
/// place its header is about: there when it takes a post, else the
/// view's first place that does; an article where it may be one.
pub fn first_choice(
    places: &[SocialPlaceInfo],
    tab: Option<&PlaceRef>,
) -> Option<(ContentKind, PlaceRef)> {
    let shown = tab.and_then(|t| places.iter().find(|p| is_place(p, t)));
    let takes_one = |p: &&SocialPlaceInfo| POST_KINDS.iter().any(|k| p.may_post.contains(k));
    let place = shown
        .filter(takes_one)
        .or_else(|| places.iter().find(takes_one))?;
    let kind = POST_KINDS
        .into_iter()
        .find(|k| place.may_post.contains(k))?;
    Some((kind, place_ref(place)))
}

/// Where a `kind` going to `to` goes: `to` still, when it takes one, or
/// when `places` are not loaded yet to say (Publish is refused there if
/// it doesn't); else nowhere yet, to be chosen again.
pub fn kept_place(
    places: &[SocialPlaceInfo],
    to: Option<&PlaceRef>,
    kind: ContentKind,
) -> Option<PlaceRef> {
    to.filter(|t| places.is_empty() || takes(places, t, kind))
        .cloned()
}

/// The places of a view, `places`, that take chat only, said at the foot
/// of ▾: "Rust Audio › # general takes chat only."
pub fn chat_only(places: &[SocialPlaceInfo]) -> Vec<String> {
    places
        .iter()
        .filter(|p| p.may_post == [ContentKind::Chat])
        .map(|p| format!("{} takes chat only.", place_label(p)))
        .collect()
}

/// The place `to` names among `places`, to show it.
pub fn info_of<'a>(places: &'a [SocialPlaceInfo], to: &PlaceRef) -> Option<&'a SocialPlaceInfo> {
    places.iter().find(|p| is_place(p, to))
}

#[cfg(test)]
#[path = "social_writer_places_tests.rs"]
mod tests;
