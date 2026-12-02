use super::*;
use crate::social_compose::WriteTo;
use crate::social_test_world::{ADA, GENERAL, HELP, file, to, world};

#[test]
fn a_draft_comes_back_only_to_where_it_goes() {
    let at = WriteTo {
        reply_to: Some("m1".into()),
        ..to("p")
    };
    let mut draft = draft_of("d1", &at, ContentKind::Chat, "x", vec![]);
    assert!(goes_to(&draft, &at));
    assert!(!goes_to(&draft, &to("p")));
    draft.kind = ContentKind::Article;
    assert!(!goes_to(&draft, &at));
}

#[test]
fn a_file_starts_a_draft_whose_text_is_saved() {
    let w = world();
    let c = w.c;
    c.writes("general", Some(to(GENERAL)));
    c.typed("no draft yet".into());
    c.keep_draft(c.message.get());
    assert!(w.drafts().is_empty());
    let m = c.message.get();
    c.expect(m);
    c.arrived(m, Ok(file("a")));
    assert_eq!(w.drafts()[0].body, "no draft yet");
    assert_eq!(w.drafts()[0].attachments.len(), 1);
    let keys = c.keys.get();
    c.typed("more".into());
    assert_eq!(c.keys.get(), keys + 1, "to be saved soon");
    c.keep_draft(m);
    assert_eq!(w.drafts()[0].body, "more");
    // What was typed last is saved when its place is left, and on ✎.
    c.typed("more yet".into());
    c.writes("help", Some(to(HELP)));
    assert_eq!(w.drafts()[0].body, "more yet");
    c.writes("general", Some(to(GENERAL)));
    c.typed("and more".into());
    c.begin_edit(w.put("m", ADA, 1), "sent".into(), Vec::new());
    assert_eq!(w.drafts()[0].body, "and more");
}

#[test]
fn a_draft_with_nothing_left_in_it_goes() {
    let w = world();
    let c = w.c;
    c.writes("general", Some(to(GENERAL)));
    let m = c.message.get();
    c.expect(m);
    c.arrived(m, Ok(file("a")));
    c.remove(c.tray.get()[0].n);
    assert!(w.drafts().is_empty());
    assert_eq!((c.draft.get(), c.place.get()), (None, None));
}

#[test]
fn a_draft_left_behind_is_resumed_once_and_not_twice_at_a_time() {
    let w = world();
    let mut draft = w
        .commands
        .start_social_draft(ADA, Some(HELP), None, ContentKind::Chat)
        .unwrap();
    draft.body = "from before".into();
    draft.attachments = vec![file("a").media];
    w.commands.save_social_draft(&draft).unwrap();
    let c = w.c;
    c.writes("general", Some(to(GENERAL)));
    assert_eq!(c.text.get(), "");
    c.writes("all", Some(to(HELP)));
    assert_eq!(c.text.get(), "from before");
    assert_eq!(c.draft.get(), Some(draft.id));
    assert_eq!(c.place.get(), Some(to(HELP)));
    assert_eq!(c.tray.get().len(), 1);
    c.writes("help", Some(to(HELP)));
    assert_eq!(c.text.get(), "", "written in All");
    // Something being written isn't replaced.
    c.writes("other", None);
    c.typed("mine".into());
    c.resume(&to(HELP));
    assert_eq!(c.text.get(), "mine");
}

#[test]
fn a_picture_looked_at_late_is_drawn_also_behind_an_edit() {
    let w = world();
    let c = w.c;
    c.writes("general", Some(to(GENERAL)));
    let m = c.message.get();
    let item = file("a");
    c.change(m, |h| h.tray.push(item.clone()));
    c.begin_edit(w.put("m", ADA, 1), "sent".into(), Vec::new());
    c.looked(m, vec![(item.media, (Some(7), Some("data:x".into())))]);
    c.clear();
    let shown = &c.tray.get()[0];
    assert_eq!(
        (shown.size, shown.thumb.as_deref()),
        (Some(7), Some("data:x"))
    );
}

#[test]
fn the_files_of_a_draft_are_looked_at() {
    let w = world();
    let png = |name| {
        w.commands
            .keep_social_bytes(name, Some("image/png"), b"png")
            .map(|kept| kept.media)
    };
    let (size, thumb) = seen(&w.commands, &png("a.png").unwrap());
    assert_eq!(size, Some(3));
    assert!(thumb.is_some());
    let gone = DraftMedia::File {
        path: "/nowhere/at/all.png".into(),
        mime: None,
    };
    assert_eq!(seen(&w.commands, &gone), (None, None));
}
