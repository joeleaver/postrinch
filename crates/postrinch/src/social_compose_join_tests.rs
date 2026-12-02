use postrinch_store::DraftMedia;

use super::*;
use crate::social_send::{Sent, send};
use crate::social_test_world::{ADA, GENERAL, HELP, file, to, world};

#[test]
fn a_late_file_joins_only_the_message_it_was_for() {
    let w = world();
    let c = w.c;
    c.writes("all", Some(to(GENERAL)));
    let first = c.message.get();
    assert!(c.expect(first));
    assert_eq!(c.place.get(), Some(to(GENERAL)), "goes there already");
    c.writes("help", Some(to(HELP)));
    c.arrived(first, Ok(file("a")));
    assert!(c.tray.get().is_empty());
    c.writes("all", Some(to(HELP)));
    assert_eq!(c.tray.get().len(), 1);
    assert_eq!(c.place.get(), Some(to(GENERAL)));
    assert_eq!(w.drafts()[0].place.as_deref(), Some(GENERAL));
    // Its message gone, a file is dropped.
    assert!(c.expect(first));
    c.done(first);
    c.arrived(first, Ok(file("b")));
    assert!(c.tray.get().is_empty());
    assert!(!c.expect(first));
}

#[test]
fn a_picture_pasted_before_editing_does_not_join_the_edited_message() {
    let w = world();
    let c = w.c;
    c.writes("general", Some(to(GENERAL)));
    let first = c.message.get();
    c.expect(first);
    c.begin_edit(w.put("m", ADA, 1), "sent".into(), Vec::new());
    c.arrived(first, Ok(file("a")));
    assert!(c.tray.get().is_empty());
    c.clear();
    assert_eq!(c.tray.get().len(), 1);
    assert_eq!(c.joining.get(), 0);
}

#[test]
fn one_refused_among_several_keeps_its_message() {
    let w = world();
    let c = w.c;
    c.writes("general", Some(to(GENERAL)));
    let m = c.message.get();
    for _ in 0..3 {
        c.expect(m);
    }
    c.arrived(m, Ok(file("a")));
    c.arrived(m, Err("b is too large".into()));
    c.arrived(m, Ok(file("c")));
    assert_eq!(c.error.get().as_deref(), Some("b is too large"));
    assert_eq!(c.tray.get().len(), 2);
}

#[test]
fn a_waiting_send_is_due_once_the_last_file_is_in_unless_one_is_refused() {
    let w = world();
    let c = w.c;
    c.writes("general", Some(to(GENERAL)));
    let m = c.message.get();
    c.expect(m);
    c.expect(m);
    c.send.set(true);
    c.arrived(m, Ok(file("a")));
    assert!(c.due.get().is_empty());
    c.came_to_nothing(m);
    assert_eq!(c.due.get(), [m]);
    c.due.set(Vec::new());
    c.expect(m);
    c.send.set(true);
    c.arrived(m, Err("no".into()));
    assert!(c.due.get().is_empty());
}

#[test]
fn a_paste_of_nothing_leaves_nothing_behind() {
    let w = world();
    let c = w.c;
    c.writes("general", Some(to(GENERAL)));
    let m = c.message.get();
    c.expect(m);
    c.came_to_nothing(m);
    assert_eq!(c.place.get(), None);
    assert!(w.drafts().is_empty());
}

#[test]
fn a_paste_of_nothing_leaves_nothing_behind_also_once_send_was_pressed() {
    let w = world();
    let c = w.c;
    c.writes("general", Some(to(GENERAL)));
    let m = c.message.get();
    c.expect(m);
    assert_eq!(c.place.get(), Some(to(GENERAL)));
    assert_eq!(send(&w.commands, c, m), Sent::Waits);
    c.came_to_nothing(m);
    assert_eq!(c.place.get(), None);
    assert!(!c.send.get());
    assert!(c.due.get().is_empty());
    // A draft it had, emptied meanwhile, goes too.
    c.pin(m);
    c.start_draft(&w.commands, m).unwrap();
    c.expect(m);
    c.send.set(true);
    c.came_to_nothing(m);
    assert_eq!((c.place.get(), c.draft.get()), (None, None));
    assert!(w.drafts().is_empty());
}

#[test]
fn a_waiting_send_is_withdrawn_by_typing_but_not_by_the_text_pasted() {
    let w = world();
    let c = w.c;
    c.writes("general", Some(to(GENERAL)));
    c.expect(c.message.get());
    c.send.set(true);
    c.pasting.set(1);
    c.typed("pasted".into());
    assert!(c.send.get());
    c.pasting.set(0);
    c.typed("pasted".into());
    assert!(c.send.get(), "nothing changed");
    c.typed("pasted and more".into());
    assert!(!c.send.get());
}

#[test]
fn files_are_made_ready_with_their_size_and_pictures_drawn() {
    let w = world();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("rack.png");
    std::fs::write(&path, b"png").unwrap();
    let item = disk_item(&w.commands, Some(ADA), path.clone(), "rack.png".into()).unwrap();
    assert_eq!((item.kind, item.size), (TrayKind::Picture, Some(3)));
    assert!(item.thumb.unwrap().starts_with("data:image/png"));
    let mime = Some("image/png".into());
    assert_eq!(item.media, DraftMedia::File { path, mime });

    let kept = kept_item(&w.commands, Some(ADA), "note.txt", b"words").unwrap();
    assert_eq!((kept.kind, kept.size), (TrayKind::File, Some(5)));
    assert!(kept.thumb.is_none());
    let bytes = w.commands.social_kept_bytes(&kept.media).unwrap();
    assert_eq!(bytes.as_deref(), Some(&b"words"[..]));
    assert_eq!(look(dir.path(), "image/png"), (None, None), "a directory");
}

#[test]
fn a_picture_pasted_into_an_edit_is_kept_while_the_edit_is_open() {
    let w = world();
    let c = w.c;
    c.writes("general", Some(to(GENERAL)));
    c.begin_edit(w.put("m", ADA, 1), "sent".into(), Vec::new());
    let editing = c.message.get();
    c.expect(editing);
    let pasted = kept_item(&w.commands, Some(ADA), "Pasted picture.png", b"\x89PNG").unwrap();
    let media = pasted.media.clone();
    c.arrived(editing, Ok(pasted));
    let collect = || w.store.collect_garbage(std::time::Duration::ZERO).unwrap();
    // No draft refers to it. Removing an account, this one's or another's,
    // collects with no grace.
    collect();
    assert!(w.commands.check_social_upload(ADA, &media).is_ok());
    // Kept too while the edit waits in another tab.
    c.writes("help", Some(to(HELP)));
    collect();
    assert!(w.commands.check_social_upload(ADA, &media).is_ok());
    c.writes("general", Some(to(GENERAL)));
    assert!(c.tray.with(|t| t.iter().any(|i| i.media == media)));

    // Done editing, nothing holds it.
    c.clear();
    assert_eq!(collect(), 1);
    assert!(w.commands.social_kept_bytes(&media).unwrap().is_none());
}
