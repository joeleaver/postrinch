use super::*;
use crate::social_stream::MessageAt;
use crate::social_test_world::{GENERAL, HELP, file, to};

fn composer() -> Composer {
    let c = Composer::new(Signal::new(Vec::new()));
    c.write_for("general");
    c
}

fn sent() -> MessageAt {
    MessageAt {
        account: "sam@forumall.example".into(),
        place: "p".into(),
        id: "m".into(),
    }
}

#[test]
fn a_draft_put_aside_is_still_being_written() {
    let c = composer();
    c.text.set("hi".into());
    c.draft.set(Some("d1".into()));
    c.write_for("help");
    assert!(c.writing("d1"));
    assert!(!c.writing("d2"));
    c.write_for("general");
    c.begin_edit(sent(), "sent".into(), Vec::new());
    assert!(c.writing("d1"), "waiting behind ✎");
}

#[test]
fn each_place_keeps_its_own_half_written_message() {
    let c = composer();
    c.text.set("for general".into());
    c.draft.set(Some("d1".into()));
    c.write_for("help");
    assert_eq!(c.text.get(), "");
    assert_eq!(c.draft.get(), None);
    c.text.set("for help".into());
    c.write_for("general");
    assert_eq!(c.text.get(), "for general");
    assert_eq!(c.draft.get(), Some("d1".into()));
    c.write_for("help");
    assert_eq!(c.text.get(), "for help");
}

#[test]
fn what_is_written_keeps_its_place_whatever_is_posted_to_since() {
    let c = composer();
    c.writes("all", Some(to(HELP)));
    c.typed("for help".into());
    c.writes("general", Some(to(GENERAL)));
    assert_eq!(c.place.get(), None);
    c.typed("for general".into());
    assert_eq!(c.place.get(), Some(to(GENERAL)));
    c.writes("all", Some(to(GENERAL)));
    assert_eq!(c.text.get(), "for help");
    assert_eq!(c.place.get(), Some(to(HELP)));
    c.writes("all", None);
    assert_eq!(c.place.get(), Some(to(HELP)));
    // Emptied, it goes where the next does.
    c.typed(String::new());
    assert_eq!(c.place.get(), None);
}

#[test]
fn a_message_is_found_by_its_number_wherever_it_is() {
    let c = composer();
    let first = c.message.get();
    c.text.set("half written".into());
    c.begin_edit(sent(), "sent".into(), Vec::new());
    assert_ne!(c.message.get(), first);
    assert!(c.change(first, |h| h.tray.push(file("a"))));
    assert!(c.tray.get().is_empty(), "behind ✎");
    assert_eq!(c.key_of(first).as_deref(), Some("general"));
    c.write_for("help");
    assert_eq!(c.key_of(first).as_deref(), Some("general"));
    assert!(c.change(first, |h| h.tray.push(file("b"))));
    c.write_for("general");
    c.clear();
    assert_eq!(c.message.get(), first);
    assert_eq!(c.tray.get().len(), 2);
    c.done(first);
    assert!(!c.change(first, |_| ()));
    assert_eq!(c.held_of(first), None);
}

#[test]
fn a_message_put_aside_is_done_with_there() {
    let c = composer();
    let first = c.message.get();
    c.text.set("half written".into());
    c.begin_edit(sent(), "sent".into(), Vec::new());
    let edit = c.message.get();
    c.write_for("help");
    c.done(edit);
    c.write_for("general");
    assert_eq!(
        (c.message.get(), c.text.get()),
        (first, "half written".into())
    );
    c.write_for("help");
    c.done(first);
    c.write_for("general");
    assert_eq!(c.text.get(), "");
}

#[test]
fn done_editing_what_was_being_written_comes_back() {
    let c = composer();
    c.text.set("half written".into());
    c.begin_edit(sent(), "sent words".into(), Vec::new());
    assert_eq!(c.text.get(), "sent words");
    c.clear();
    assert_eq!(c.text.get(), "half written");
    assert!(c.editing.get().is_none());
    c.clear();
    assert_eq!(c.text.get(), "");
}

#[test]
fn a_removed_account_s_messages_go_and_the_others_stay() {
    use crate::social_test_world::ADA;
    use postrinch_social::{DraftFileUpload, DraftUploadState};

    let c = composer();
    // Ada's message, with Sam's sent one being edited over it.
    c.writes("all", Some(to(HELP)));
    c.typed("as ada".into());
    c.begin_edit(sent(), "sam's words".into(), Vec::new());
    let sams = c.message.get();
    // Elsewhere, Ada's only, and one not yet going anywhere.
    c.writes("general", Some(to(GENERAL)));
    c.typed("ada in general".into());
    c.writes("help", None);
    c.typed("nowhere yet".into());
    c.writes("help", Some(to(HELP)));
    let upload = |account: &str, draft: &str| DraftFileUpload {
        account: account.into(),
        draft: draft.into(),
        media: file("a").media,
        state: DraftUploadState::Uploading { sent: 0, total: 0 },
    };
    c.uploads.set(vec![
        upload(ADA, "d-ada"),
        upload("sam@forumall.example", "d-sam"),
    ]);

    c.forget_account("ADA@groups.example");

    assert_eq!(c.text.get(), "nowhere yet");
    assert_eq!(c.to.get(), None, "nothing more goes as Ada");
    let drafts: Vec<String> = c.uploads.get().into_iter().map(|u| u.draft).collect();
    assert_eq!(drafts, ["d-sam"]);
    c.write_for("general");
    assert_eq!(c.text.get(), "", "Ada's message in general went");
    c.write_for("all");
    assert_eq!(c.message.get(), sams);
    assert_eq!(c.text.get(), "sam's words");
    // Done editing, Ada's message is not behind it any more.
    c.clear();
    assert_eq!(c.text.get(), "");
}

#[test]
fn cancel_asks_only_when_the_edit_changed_the_message() {
    let c = composer();
    let kept = crate::social_compose::uploaded_item(
        serde_json::json!({ "id": "a1", "filename": "a.png" }),
    );
    c.begin_edit(sent(), "sent words".into(), vec![c.numbered(kept)]);
    // Spaces at the ends go when it is sent: no change.
    c.text.set("sent words  \n".into());
    assert!(!c.edit_changed());
    c.cancel_edit();
    assert!(
        c.editing.get().is_none(),
        "nothing changed: it stops at once"
    );
    assert!(!c.stopping.get());

    let kept = crate::social_compose::uploaded_item(
        serde_json::json!({ "id": "a1", "filename": "a.png" }),
    );
    c.begin_edit(sent(), "sent words".into(), vec![c.numbered(kept)]);
    let n = c.tray.with(|t| t[0].n);
    c.remove(n);
    assert!(c.edit_changed(), "a file taken off is a change");
    c.cancel_edit();
    assert!(
        c.stopping.get() && c.editing.get().is_some(),
        "it asks first"
    );
    c.keep_editing();
    assert!(!c.stopping.get() && c.tray.with(Vec::is_empty));

    c.cancel_edit();
    c.clear();
    assert!(!c.stopping.get() && c.editing.get().is_none());
}

#[test]
fn the_question_ends_when_the_composer_writes_elsewhere() {
    let c = composer();
    c.begin_edit(sent(), "sent".into(), Vec::new());
    c.text.set("changed".into());
    c.cancel_edit();
    assert!(c.stopping.get());
    c.write_for("help");
    assert!(!c.stopping.get(), "the question was the other place's edit");
}
