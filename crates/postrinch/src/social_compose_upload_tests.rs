use super::*;
use crate::social_test_world::{ADA, GENERAL, HELP, file, to, world};

#[test]
fn a_file_taken_out_leaves_the_draft_and_what_was_heard_of_it() {
    let w = world();
    let c = w.c;
    c.writes("general", Some(to(GENERAL)));
    let m = c.message.get();
    // The second twice.
    for id in ["a", "b", "b"] {
        c.expect(m);
        c.arrived(m, Ok(file(id)));
    }
    let draft = c.draft.get().unwrap();
    c.uploads.set(
        ["a", "b"]
            .map(|id| DraftFileUpload {
                account: ADA.into(),
                draft: draft.clone(),
                media: file(id).media,
                state: DraftUploadState::Uploading { sent: 1, total: 2 },
            })
            .into(),
    );
    let n = |i: usize| c.tray.get()[i].n;
    c.remove(n(2));
    assert_eq!(c.uploads.get().len(), 2, "still in the tray once");
    c.remove(n(1));
    assert_eq!(c.uploads.get().len(), 1);
    assert_eq!(w.drafts()[0].attachments, [file("a").media]);
    c.remove(n(0));
    assert!(c.uploads.get().is_empty());
    assert!(w.drafts().is_empty());
}

#[test]
fn another_place_chosen_takes_what_is_written_there() {
    let w = world();
    let c = w.c;
    c.writes("all", Some(to(GENERAL)));
    c.move_to(&to(HELP).place);
    assert_eq!(c.place.get(), None, "nothing is being written");
    let m = c.message.get();
    c.expect(m);
    c.arrived(m, Ok(file("a")));
    c.send.set(true);
    c.move_to(&to(HELP).place);
    assert_eq!(c.place.get(), Some(to(HELP)));
    assert_eq!(w.drafts()[0].place.as_deref(), Some(HELP));
    assert!(!c.send.get());
    // Editing, the message stays where it is.
    c.begin_edit(w.put("m", ADA, 1), "sent".into(), Vec::new());
    c.move_to(&to(GENERAL).place);
    c.clear();
    assert_eq!(c.place.get(), Some(to(HELP)));
}
