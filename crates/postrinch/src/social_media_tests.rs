use postrinch_commands::SocialPending;
use postrinch_store::SocialContent;
use serde_json::json;

use super::*;
use crate::social_test_world::{GENERAL, message};

const BOB: &str = "bob@a.example";

fn attachment(id: &str, mime: &str, name: &str) -> serde_json::Value {
    json!({ "id": id, "mime": mime, "url": format!("https://cdn.example/{id}"),
            "size": 1024, "filename": name })
}

/// A message by `author` in `place` carrying `files`.
fn carrying(place: &str, author: &str, files: Vec<serde_json::Value>) -> SocialItem {
    let mut message = message(place, "m1", author, 1_700_000_000_000);
    message.message["attachments"] = json!(files);
    SocialItem {
        message,
        posted: true,
        replies: 0,
        pending: None,
        apart: false,
        newest_unread_reply: None,
        quote: None,
    }
}

#[test]
fn a_types_word_picks_a_box_or_a_card_and_a_name_what_may_be_opened() {
    let kind = |mime, name| kind(mime, Some(name));
    assert_eq!(kind("image/jpeg", "stage.jpg"), Kind::Picture);
    assert_eq!(kind("image/PNG; a=b", "stage"), Kind::Picture);
    assert_eq!(kind("image/svg+xml", "logo.svg"), Kind::File);
    assert_eq!(kind("video/mp4", "rehearsal.mp4"), Kind::Video);
    assert_eq!(kind("application/pdf", "setlist.pdf"), Kind::File);
    // Whatever it says it is.
    for claimed in ["image/png", "video/mp4", "application/pdf", "text/plain"] {
        assert_eq!(kind(claimed, "setup.exe"), Kind::Program);
        assert_eq!(kind(claimed, "setup.exe."), Kind::Program);
        assert_eq!(kind(claimed, "a\u{202e}fdp.desktop"), Kind::Program);
    }
    // Without an extension the system would look into it for what it is.
    assert_eq!(kind("text/plain", "notes"), Kind::Program);
    assert_eq!(kind("video/mp4", ".mp4"), Kind::Program);
}

#[test]
fn what_a_message_carries_is_listed_plainly() {
    let mut item = carrying(
        GENERAL,
        BOB,
        vec![
            attachment("att_1", "application/zip", "../st\u{202e}ems.zip"),
            json!({ "id": "att_2", "mime": "image/png" }),
            attachment("att_3", "image/png", "stage.png"),
        ],
    );
    let media = media_of(&item);
    // What is not an attachment is none.
    assert_eq!(media.len(), 2);
    assert_eq!(media[0].name, "stems.zip");
    assert_eq!(media[0].mark(), "ZIP");
    assert_eq!(media[1].line(), "stage.png \u{b7} 1 KB");
    let posted = media[1].posted().unwrap();
    assert_eq!(posted.media.url, "https://cdn.example/att_3");
    assert_eq!(
        (posted.place.as_str(), posted.message.as_str()),
        (GENERAL, "m1")
    );

    item.message.deleted = true;
    assert!(media_of(&item).is_empty());
}

#[test]
fn what_is_still_to_be_uploaded_follows_what_is() {
    let uploaded = attachment("att_1", "image/png", "a.png");
    let mut item = carrying(GENERAL, BOB, vec![uploaded.clone()]);
    item.pending = Some(SocialPending {
        client_id: "c1".into(),
        attempts: 0,
        error: None,
        refused: false,
        content: Some(SocialContent {
            attachments: vec![
                DraftMedia::Uploaded {
                    attachment: uploaded,
                },
                DraftMedia::File {
                    path: "/home/me/stems.zip".into(),
                    mime: Some("application/zip".into()),
                },
                DraftMedia::Kept {
                    blob: "b1".into(),
                    name: "pasted.png".into(),
                    mime: Some("image/png".into()),
                },
            ],
            ..SocialContent::default()
        }),
    });
    let media = media_of(&item);
    let shown: Vec<_> = media.iter().map(|m| (m.name.as_str(), m.kind)).collect();
    assert_eq!(
        shown,
        [
            ("a.png", Kind::Picture),
            ("stems.zip", Kind::File),
            ("pasted.png", Kind::Picture),
        ]
    );
    assert!(media[1].posted().is_none());
}

#[test]
fn a_file_without_a_hash_is_only_the_same_as_its_own_message_says() {
    let unhashed = attachment("att_1", "image/png", "a.png");
    let mut hashed = unhashed.clone();
    hashed["hash"] = json!("sha256:abc");
    let of = |file: &serde_json::Value, id: &str| {
        let mut item = carrying(GENERAL, BOB, vec![file.clone()]);
        item.message.id = id.into();
        media_of(&item).remove(0).key
    };
    // Two messages' files the issuer calls by one id are two files...
    assert_ne!(of(&unhashed, "m1"), of(&unhashed, "m2"));
    // ...unless their hash says they are one.
    assert_eq!(of(&hashed, "m1"), of(&hashed, "m2"));
    // One message's file is itself, read again.
    assert_eq!(of(&unhashed, "m1"), of(&unhashed, "m1"));
}
