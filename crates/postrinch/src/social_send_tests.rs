use super::*;
use crate::social_compose::WriteTo;
use crate::social_test_world::{ADA, GENERAL, HELP, World, file, to, world};

fn posted(w: &World, place: &str) -> Vec<String> {
    let page = w.commands.social_place_page(ADA, place, None, 10).unwrap();
    let text = |m: &serde_json::Value| m["content"]["text"].as_str().unwrap().to_owned();
    page.items
        .iter()
        .map(|i| text(&i.message.message))
        .collect()
}

#[test]
fn a_message_goes_where_it_was_written_for_and_the_composer_empties() {
    let w = world();
    let c = w.c;
    c.writes("all", Some(to(HELP)));
    c.typed(" for help ".into());
    let first = c.message.get();
    // Meanwhile something was sent in another tab, and All posts there now.
    c.writes("general", Some(to(GENERAL)));
    c.typed("for general".into());
    send(&w.commands, c, c.message.get());
    c.writes("all", Some(to(GENERAL)));
    assert_eq!(
        send(&w.commands, c, first),
        Sent::Posted {
            account: ADA.into(),
            stream: Some(("all".into(), to(HELP).place)),
        }
    );
    assert_eq!(posted(&w, HELP), ["for help"]);
    assert_eq!(posted(&w, GENERAL), ["for general"]);
    assert!(c.held().is_empty());
    assert_ne!(c.message.get(), first);
    assert_eq!((c.draft.get(), c.place.get()), (None, None));
}

#[test]
fn a_reply_answers_its_message() {
    let w = world();
    w.put("m", "bob@far.example", 1);
    let at = WriteTo {
        reply_to: Some("m".into()),
        ..to(GENERAL)
    };
    w.c.writes("thread", Some(at));
    w.c.typed("yes".into());
    let sent = send(&w.commands, w.c, w.c.message.get());
    assert!(
        matches!(sent, Sent::Posted { stream: None, .. }),
        "{sent:?}"
    );
    let thread = w
        .commands
        .social_thread(ADA, GENERAL, "m")
        .unwrap()
        .unwrap();
    assert_eq!(thread.replies.len(), 1);
}

#[test]
fn nothing_to_send_or_nowhere_to_sends_nothing() {
    let w = world();
    let c = w.c;
    c.writes("general", Some(to(GENERAL)));
    c.typed("  ".into());
    assert_eq!(send(&w.commands, c, c.message.get()), Sent::Not);
    c.writes("nowhere", None);
    c.typed("words".into());
    assert_eq!(send(&w.commands, c, c.message.get()), Sent::Not);
    assert_eq!(c.text.get(), "words");
    assert_eq!(send(&w.commands, c, 999), Sent::Not, "gone");
    assert!(w.drafts().is_empty());
}

#[test]
fn send_waits_for_a_file_being_read_and_takes_it_along() {
    let w = world();
    let c = w.c;
    c.writes("general", Some(to(GENERAL)));
    c.typed("with a picture".into());
    let m = c.message.get();
    c.expect(m);
    assert_eq!(send(&w.commands, c, m), Sent::Waits);
    assert!(posted(&w, GENERAL).is_empty());
    c.writes("help", Some(to(HELP)));
    c.typed("the next".into());
    c.arrived(m, Ok(file("a")));
    assert_eq!(c.due.get(), [m]);
    assert!(matches!(send(&w.commands, c, m), Sent::Posted { .. }));
    assert_eq!(posted(&w, GENERAL), ["with a picture"]);
    let page = w.commands.social_place_page(ADA, GENERAL, None, 1).unwrap();
    let files = page.items[0].message.message["attachments"]
        .as_array()
        .unwrap()
        .len();
    assert_eq!(files, 1);
    assert_eq!(c.text.get(), "the next", "left as it was");
}

#[test]
fn a_failure_is_said_and_the_text_stays_queued_once_when_sent_again() {
    let w = world();
    let c = w.c;
    c.writes("gone", Some(to("https://groups.example/none")));
    c.typed("words".into());
    let m = c.message.get();
    assert_eq!(send(&w.commands, c, m), Sent::Not);
    assert!(c.error.get().is_some());
    assert_eq!(c.text.get(), "words");
    send(&w.commands, c, m);
    assert!(w.drafts().len() <= 1);
}

#[test]
fn an_edit_is_saved_and_what_was_being_written_comes_back() {
    let w = world();
    let c = w.c;
    c.writes("general", Some(to(GENERAL)));
    c.typed("half written".into());
    c.begin_edit(w.put("m", ADA, 1), "hi".into(), Vec::new());
    c.typed(String::new());
    assert_eq!(send(&w.commands, c, c.message.get()), Sent::Not);
    assert!(c.error.get().is_some());
    c.typed("hello".into());
    assert_eq!(
        send(&w.commands, c, c.message.get()),
        Sent::Edited {
            account: ADA.into()
        }
    );
    assert_eq!(posted(&w, GENERAL), ["hello"]);
    assert_eq!(c.text.get(), "half written");
    assert_eq!(c.place.get(), Some(to(GENERAL)));
}
