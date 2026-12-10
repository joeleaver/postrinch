use postrinch_store::{PlaceCursors, PlaceKind, SocialPlace};

use super::*;

use ContentKind::{Article, Chat, Memo};

fn place(account: &str, name: &str, may_post: &[ContentKind]) -> SocialPlaceInfo {
    SocialPlaceInfo {
        place: SocialPlace {
            account: account.into(),
            id: format!("https://groups.example/c/{name}"),
            kind: PlaceKind::Channel,
            group: None,
            followed: true,
            last_activity: None,
            object: serde_json::json!({}),
            cursors: PlaceCursors::default(),
            read_marker: None,
            notices: None,
            muted: false,
        },
        name: name.into(),
        group_name: Some("Synth Makers".into()),
        unread: 0,
        mentions: 0,
        may_post: may_post.to_vec(),
        may_reply: may_post.to_vec(),
        may_reply_to: None,
        may_react: true,
        may_moderate: false,
        call_powers: postrinch_commands::CallPowers::default(),
        group_owner: None,
        pending: None,
    }
}

fn names(places: &[SocialPlaceInfo]) -> Vec<&str> {
    places.iter().map(|p| p.name.as_str()).collect()
}

fn world() -> Vec<SocialPlaceInfo> {
    vec![
        place("joe@forumall.app", "general", &[Chat]),
        place("joe@forumall.app", "blog", &[Chat, Memo, Article]),
        place("joe@forumall.app", "notes", &[Memo]),
        place("joe@ofscp.org", "proposals", &[Chat, Article]),
        place("joe@ofscp.org", "replies", &[]),
    ]
}

#[test]
fn only_places_taking_the_kind_are_offered_across_accounts() {
    let all = world();
    assert_eq!(names(&places_for(&all, Article)), ["blog", "proposals"]);
    assert_eq!(names(&places_for(&all, Memo)), ["blog", "notes"]);
}

#[test]
fn new_post_writes_where_the_header_is_and_an_article_where_it_may() {
    let all = world();
    let notes = place_ref(&all[2]);
    assert_eq!(first_choice(&all, Some(&notes)), Some((Memo, notes)));
    // The tab takes chat only: the view's first place that takes a post.
    let general = place_ref(&all[0]);
    assert_eq!(
        first_choice(&all, Some(&general)),
        Some((Article, place_ref(&all[1])))
    );
    assert_eq!(
        first_choice(&all, None),
        Some((Article, place_ref(&all[1])))
    );
    assert_eq!(first_choice(&all[..1], None), None);
}

#[test]
fn switching_kind_keeps_the_place_only_when_it_takes_the_other() {
    let all = world();
    let blog = place_ref(&all[1]);
    let proposals = place_ref(&all[3]);
    assert_eq!(kept_place(&all, Some(&blog), Memo), Some(blog.clone()));
    assert_eq!(kept_place(&all, Some(&proposals), Memo), None);
    assert_eq!(kept_place(&all, None, Article), None);
    // Before the places are loaded nothing says it doesn't: it stays.
    assert_eq!(kept_place(&[], Some(&proposals), Memo), Some(proposals));
}

#[test]
fn a_view_offers_new_post_when_a_place_takes_one() {
    let all = world();
    assert!(writes_posts(&all));
    assert!(!writes_posts(&all[..1]));
    assert!(!writes_posts(&all[4..]));
}

#[test]
fn the_places_that_take_chat_only_say_so() {
    assert_eq!(
        chat_only(&world()),
        ["\u{2068}Synth Makers\u{2069} \u{203a} # \u{2068}general\u{2069} takes chat only."]
    );
}
