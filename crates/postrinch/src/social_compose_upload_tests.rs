use super::*;

#[test]
fn a_draft_comes_back_only_to_where_it_goes() {
    let to = WriteTo {
        place: PlaceRef {
            account: "Sam@Forumall.example".into(),
            id: "p".into(),
        },
        reply_to: Some("m1".into()),
    };
    let draft = draft_of("d1", &to.place, Some("m1"), ContentKind::Chat, "x", vec![]);
    assert!(goes_to(&draft, &to));
    let not_reply = WriteTo {
        reply_to: None,
        ..to.clone()
    };
    assert!(!goes_to(&draft, &not_reply));
    let article = SocialDraft {
        kind: ContentKind::Article,
        ..draft
    };
    assert!(!goes_to(&article, &to));
}
