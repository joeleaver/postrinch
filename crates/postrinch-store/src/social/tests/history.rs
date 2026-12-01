//! Older pages kept, and a place's history forgotten with its messages.

use super::*;

fn page(ids: &[(&str, i64)]) -> Vec<OlderMessage> {
    ids.iter()
        .map(|&(id, created)| OlderMessage {
            message: SocialMessage {
                unread: false,
                ..message(ADA, GENERAL, id, created)
            },
            search_text: id.into(),
        })
        .collect()
}

fn kept(store: &Store) -> Vec<(i64, String)> {
    store.social_place_message_ids(ADA, GENERAL).unwrap()
}

fn cursors(store: &Store) -> PlaceCursors {
    store.social_place(ADA, GENERAL).unwrap().unwrap().cursors
}

#[test]
fn a_page_is_kept_with_where_the_next_starts() {
    let (_dir, store) = ada_with_general();
    let newest = message(ADA, GENERAL, "m3", 3);
    store.put_social_message(&newest, "m3").unwrap();
    let older = store
        .keep_older_social_messages(
            ADA,
            GENERAL,
            page(&[("m3", 3), ("m2", 2), ("m1", 1)]),
            |here, _| {
                assert_eq!(here.id, "m3");
                None
            },
            |place| {
                place.cursors.older = Some("next".into());
                true
            },
        )
        .unwrap()
        .unwrap();
    let new: Vec<_> = older.put.iter().map(|p| (p.new, p.put.changed)).collect();
    assert_eq!(new, [(false, false), (true, true), (true, true)]);
    let ids = [(3, "m3".into()), (2, "m2".into()), (1, "m1".into())];
    assert_eq!(kept(&store), ids);
    assert_eq!(cursors(&store).older.as_deref(), Some("next"));
    assert_eq!(store.social_unread_count(ADA, GENERAL).unwrap(), 1);
}

#[test]
fn a_page_for_a_place_changed_or_gone_is_not_kept() {
    let (_dir, store) = ada_with_general();
    let keep = |still: bool| {
        store
            .keep_older_social_messages(
                ADA,
                GENERAL,
                page(&[("m1", 1)]),
                |_, older| Some(older),
                |place| {
                    place.cursors.complete = true;
                    still
                },
            )
            .unwrap()
    };
    assert_eq!(keep(false), None);
    assert!(kept(&store).is_empty());
    assert!(!cursors(&store).complete);
    store.remove_social_place(ADA, GENERAL).unwrap();
    assert_eq!(keep(true), None);
    assert!(kept(&store).is_empty());
}

#[test]
fn the_last_message_forgotten_takes_where_scrolling_got_to_with_it() {
    let (_dir, store) = ada_with_general();
    for (id, created) in [("m1", 1), ("m2", 2)] {
        store
            .put_social_message(&message(ADA, GENERAL, id, created), id)
            .unwrap();
    }
    store
        .change_social_place(ADA, GENERAL, |p| {
            p.cursors.live = Some("live".into());
            p.cursors.older = Some("older".into());
            p.cursors.sent_complete = true;
        })
        .unwrap();
    store.remove_social_message(ADA, GENERAL, "m1").unwrap();
    assert_eq!(cursors(&store).older.as_deref(), Some("older"));
    store.remove_social_message(ADA, GENERAL, "m2").unwrap();
    let emptied = PlaceCursors {
        live: Some("live".into()),
        ..PlaceCursors::default()
    };
    assert_eq!(cursors(&store), emptied);
}
