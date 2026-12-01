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
