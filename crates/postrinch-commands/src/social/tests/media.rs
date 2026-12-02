//! Keeping pasted bytes, and checking a file as it joins a composer.

use postrinch_store::{DraftMedia, SocialProvider};

use super::*;

#[test]
fn pasted_bytes_are_kept_until_sent_and_empty_ones_refused() {
    let world = world();
    let kept = world
        .commands
        .keep_social_bytes("Pasted picture.png", Some("image/png"), b"\x89PNG")
        .unwrap()
        .media;
    let DraftMedia::Kept { blob, name, mime } = &kept else {
        panic!("expected kept bytes, got {kept:?}");
    };
    assert_eq!(name, "Pasted picture.png");
    assert_eq!(mime.as_deref(), Some("image/png"));
    assert_eq!(
        world.store.social_kept_bytes(blob).unwrap().unwrap(),
        b"\x89PNG"
    );
    let read = |media: &DraftMedia| world.commands.social_kept_bytes(media).unwrap();
    assert_eq!(read(&kept).as_deref(), Some(&b"\x89PNG"[..]));
    // Nothing is kept for a file on disk, or bytes since swept away.
    assert_eq!(
        read(&DraftMedia::File {
            path: "/tmp/x.png".into(),
            mime: None
        }),
        None
    );
    assert_eq!(
        read(&DraftMedia::Kept {
            blob: "0".repeat(64),
            name: "x.png".into(),
            mime: None
        }),
        None
    );
    assert!(refused(world.commands.keep_social_bytes("x.png", None, b"")).contains("is empty"));
}

#[test]
fn a_file_joining_a_composer_is_checked_against_the_home_providers_limit() {
    let world = world();
    let fits = world
        .commands
        .keep_social_bytes("ok.txt", None, b"ok")
        .unwrap()
        .media;
    let big = world
        .commands
        .keep_social_bytes("notes.txt", None, b"too big")
        .unwrap()
        .media;
    // No limit said: anything kept goes.
    assert!(world.commands.check_social_upload(ADA, &big).is_ok());
    world
        .store
        .put_social_provider(&SocialProvider {
            domain: "groups.example".into(),
            discovery: json!({}),
            capabilities: json!({ "limits": { "maxUploadBytes": 4 } }),
            clock_offset_ms: 0,
        })
        .unwrap();
    assert!(world.commands.check_social_upload(ADA, &fits).is_ok());
    assert!(
        refused(world.commands.check_social_upload(ADA, &big))
            .contains("more than groups.example takes")
    );
    let gone = DraftMedia::File {
        path: "/nowhere/at/all.png".into(),
        mime: None,
    };
    assert!(refused(world.commands.check_social_upload(ADA, &gone)).contains("no file"));
    // An account this caller doesn't have.
    assert!(
        world
            .commands
            .check_social_upload("nobody@nowhere.example", &fits)
            .is_err()
    );
}

#[test]
fn a_body_loads_no_picture() {
    let world = world();
    let mut m = message(
        ADA,
        GENERAL,
        "m1",
        1,
        "bob@home.example",
        "see ![stage](attachment:att_1) and ![far](https://far.example/p.png)",
    );
    m.message["attachments"] = json!([{
        "id": "att_1", "mime": "image/png", "size": 10, "url": "https://cdn.example/att_1",
    }]);
    let shown = world.commands.render_social_body(&m).unwrap().html;
    assert!(shown.contains("see "), "{shown}");
    for source in ["<img", "src=", "cdn.example", "data:"] {
        assert!(!shown.contains(source), "{shown}");
    }
}
