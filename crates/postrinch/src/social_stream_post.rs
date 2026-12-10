//! Where a view's composer posts (the Social mockup's composer, the
//! authoring mockup's "Posting to # general ▾"): on a tab, that place, if
//! the person may chat there; in "All", the place they last chose or
//! posted to, else the view's first place that takes chat, with ▾
//! offering the others.

use postrinch_commands::SocialPlaceInfo;
use postrinch_store::{ContentKind, PlaceRef};

use crate::social_ui::is_place;

/// Whether the person may post a chat message in `place`.
pub fn takes_chat(place: &SocialPlaceInfo) -> bool {
    place.may_post.contains(&ContentKind::Chat)
}

/// The place the composer posts to: `tab`'s when one is chosen, else
/// `chosen` when it still takes chat, else the first that does. `None`
/// where the person may post nowhere shown, and the composer is left out.
pub fn posts_to<'a>(
    places: &'a [SocialPlaceInfo],
    tab: Option<&PlaceRef>,
    chosen: Option<&PlaceRef>,
) -> Option<&'a SocialPlaceInfo> {
    let mut open = places.iter().filter(|p| takes_chat(p));
    match tab {
        Some(tab) => open.find(|p| is_place(p, tab)),
        None => {
            let chosen =
                chosen.and_then(|c| places.iter().find(|p| takes_chat(p) && is_place(p, c)));
            chosen.or_else(|| open.next())
        }
    }
}

/// The places ▾ offers: in "All", every place that takes chat when there
/// are two or more; none on a tab.
pub fn post_choices(places: &[SocialPlaceInfo], tab: Option<&PlaceRef>) -> Vec<SocialPlaceInfo> {
    if tab.is_some() {
        return Vec::new();
    }
    let open: Vec<SocialPlaceInfo> = places.iter().filter(|p| takes_chat(p)).cloned().collect();
    if open.len() > 1 { open } else { Vec::new() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use postrinch_store::{PlaceCursors, PlaceKind, SocialPlace};

    fn place(id: &str, chat: bool) -> SocialPlaceInfo {
        SocialPlaceInfo {
            place: SocialPlace {
                account: "sam@forumall.example".into(),
                id: id.into(),
                kind: PlaceKind::Channel,
                group: None,
                followed: false,
                last_activity: None,
                object: serde_json::json!({}),
                cursors: PlaceCursors::default(),
                read_marker: None,
                notices: None,
                muted: false,
            },
            name: id.into(),
            group_name: None,
            unread: 0,
            mentions: 0,
            may_post: if chat {
                vec![ContentKind::Chat]
            } else {
                vec![ContentKind::Article]
            },
            may_reply: Vec::new(),
            may_reply_to: None,
            may_react: true,
            may_moderate: false,
            call_powers: postrinch_commands::CallPowers::default(),
            group_owner: None,
            pending: None,
        }
    }

    fn r(id: &str) -> PlaceRef {
        PlaceRef {
            account: "Sam@Forumall.example".into(),
            id: id.into(),
        }
    }

    #[test]
    fn a_tab_posts_to_its_own_place_only_when_it_takes_chat() {
        let places = [place("general", true), place("news", false)];
        assert_eq!(
            posts_to(&places, Some(&r("general")), None).map(|p| p.name.as_str()),
            Some("general")
        );
        assert!(posts_to(&places, Some(&r("news")), Some(&r("general"))).is_none());
    }

    #[test]
    fn all_posts_where_the_person_chose_else_the_first_that_takes_chat() {
        let places = [
            place("news", false),
            place("general", true),
            place("help", true),
        ];
        assert_eq!(
            posts_to(&places, None, None).map(|p| p.name.as_str()),
            Some("general")
        );
        assert_eq!(
            posts_to(&places, None, Some(&r("help"))).map(|p| p.name.as_str()),
            Some("help")
        );
        // A choice that no longer takes chat falls back.
        assert_eq!(
            posts_to(&places, None, Some(&r("news"))).map(|p| p.name.as_str()),
            Some("general")
        );
        assert!(posts_to(&[place("news", false)], None, None).is_none());
    }

    #[test]
    fn the_chooser_offers_the_places_that_take_chat_in_all_when_there_is_a_choice() {
        let places = [
            place("news", false),
            place("general", true),
            place("help", true),
        ];
        let names: Vec<String> = post_choices(&places, None)
            .into_iter()
            .map(|p| p.name)
            .collect();
        assert_eq!(names, ["general", "help"]);
        assert!(post_choices(&places, Some(&r("general"))).is_empty());
        assert!(post_choices(&places[..2], None).is_empty());
    }
}
