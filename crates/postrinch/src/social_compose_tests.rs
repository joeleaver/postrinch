use std::path::PathBuf;

use postrinch_store::{ContentKind, DraftMedia, PlaceRef};
use serde_json::json;

use crate::social_compose::*;

#[test]
fn send_wants_words_or_a_file() {
    assert!(!sendable("  \n ", 0));
    assert!(sendable(" hi ", 0));
    assert!(sendable("", 1));
}

#[test]
fn the_draft_carries_the_text_trimmed_its_files_and_where_it_goes() {
    let place = PlaceRef {
        account: "Sam@Forumall.example".into(),
        id: "https://forumall.example/api/groups/g/channels/c".into(),
    };
    let file = DraftMedia::File {
        path: PathBuf::from("/tmp/rack.jpg"),
        mime: Some("image/jpeg".into()),
    };
    let draft = draft_of(
        "d1",
        &WriteTo {
            place: place.clone(),
            reply_to: Some("m7".into()),
        },
        ContentKind::Chat,
        "  Here it is.\n",
        vec![file.clone()],
    );
    assert_eq!(draft.id, "d1");
    assert_eq!(draft.account, "sam@forumall.example");
    assert_eq!(draft.place.as_deref(), Some(place.id.as_str()));
    assert_eq!(draft.reply_to.as_deref(), Some("m7"));
    assert_eq!(draft.body, "Here it is.");
    assert_eq!(draft.attachments, [file]);
}

#[test]
fn a_file_already_sent_shows_in_the_tray_by_name_size_and_kind() {
    let item = uploaded_item(json!({
        "id": "a1", "mime": "video/mp4", "filename": "rack-tour.mp4", "size": 50_331_648
    }));
    assert_eq!(item.kind, TrayKind::Video);
    assert_eq!(item.label(), "rack-tour.mp4 · 48 MB");
    assert!(matches!(item.media, DraftMedia::Uploaded { .. }));
    let bare = uploaded_item(json!({ "id": "a2" }));
    assert_eq!(
        (bare.kind, bare.label()),
        (TrayKind::File, "Attachment".to_owned())
    );
    assert_eq!(TrayKind::of_mime("image/png"), TrayKind::Picture);
}
