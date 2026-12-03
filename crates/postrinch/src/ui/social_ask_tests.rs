//! When the note's text box has focus: from its opening, and never taken
//! from where the person is typing since.

use postrinch_commands::{SocialDirectoryGroup, SocialGroupStanding};
use rinch::testing::TestApp;

use super::*;
use crate::ui::social_directory;

fn group(name: &str) -> SocialDirectoryGroup {
    SocialDirectoryGroup {
        account: "ada@home.example".into(),
        uri: "https://far.example/api/groups/g1".into(),
        name: name.into(),
        standing: SocialGroupStanding::Outside {
            policy: Some("request".into()),
        },
        group: None,
        channels: Vec::new(),
    }
}

struct Window {
    app: TestApp,
    state: State,
    browsing: Signal<bool>,
    elsewhere: Signal<String>,
}

/// All channels with one group to ask, its note just opened, beside a
/// field elsewhere in the window.
fn window() -> Window {
    let state = State::new();
    let browsing = Signal::new(true);
    let elsewhere = Signal::new(String::new());
    state
        .social
        .join
        .groups
        .set(Some(vec![group("Tape Loops")]));
    let app = TestApp::builder(move |__scope| {
        rsx! {
            div {
                input {
                    class: "elsewhere",
                    oninput: move |v: String| elsewhere.set(v),
                }
                if browsing.get() {
                    {social_directory::social_directory(__scope, state)}
                }
            }
        }
    })
    .size(800, 600)
    .mount();
    let mut window = Window {
        app,
        state,
        browsing,
        elsewhere,
    };
    state.open_ask(&GroupAt::of(&group("")));
    window.app.settle();
    window
}

impl Window {
    fn note(&self) -> String {
        let at = GroupAt::of(&group(""));
        self.state.social.join.notes.with(|n| n[&at].text.clone())
    }

    fn sync(&mut self, name: &str) {
        let groups = self.state.social.join.groups;
        groups.set(Some(vec![group(name)]));
        self.app.settle();
    }

    fn filter(&mut self, filter: &str) {
        self.state.social.join.filter.set(filter.into());
        self.app.settle();
    }

    fn browse(&mut self, browsing: bool) {
        self.browsing.set(browsing);
        self.app.settle();
    }
}

#[test]
fn the_note_takes_focus_as_it_opens() {
    let mut w = window();
    w.app.type_text("Hello");
    assert_eq!(w.note(), "Hello");
    let at = GroupAt::of(&group(""));
    w.state.close_ask(&at);
    w.app.settle();
    w.state.open_ask(&at);
    w.app.settle();
    w.app.type_text("Again");
    assert_eq!(w.note(), "Again", "and each time it opens");
}

#[test]
fn a_note_built_again_takes_nothing_typed_elsewhere() {
    let mut w = window();
    w.app.type_text("Hello");
    w.app.focus(".elsewhere");
    w.app.type_text("a");
    w.sync("Tape Loops renamed");
    w.app.type_text("b");
    w.filter("nothing matches");
    assert!(w.app.query(".sask").is_none());
    w.filter("");
    assert!(w.app.query(".sask").is_some());
    w.app.type_text("c");
    w.browse(false);
    assert!(w.app.query(".sask").is_none());
    w.browse(true);
    assert!(w.app.query(".sask").is_some());
    w.app.type_text("d");
    assert_eq!(w.elsewhere.get(), "abcd");
    assert_eq!(w.note(), "Hello");
}

#[test]
fn a_sync_leaves_the_person_typing_in_the_note() {
    let mut w = window();
    w.app.type_text("Hel");
    w.sync("Tape Loops renamed");
    assert_eq!(
        w.app.query(".sdir-name").unwrap().text_content().as_deref(),
        Some("\u{2068}Tape Loops renamed\u{2069}"),
        "the row says what is new"
    );
    w.app.type_text("lo");
    assert_eq!(w.note(), "Hello");
    // Nor does one that lists another group, before it and then after.
    let mut other = group("Field Recordings");
    other.uri = "https://far.example/api/groups/g2".into();
    let tape = group("Tape Loops");
    for groups in [vec![other.clone(), tape.clone()], vec![tape, other]] {
        w.state.social.join.groups.set(Some(groups));
        w.app.settle();
        w.app.type_text("!");
    }
    assert_eq!(w.note(), "Hello!!");
}

#[test]
fn a_group_no_longer_to_be_asked_has_no_note() {
    let mut w = window();
    let mut asked = group("Tape Loops");
    asked.standing = SocialGroupStanding::Asked;
    w.state.social.join.groups.set(Some(vec![asked]));
    w.app.settle();
    assert!(w.app.query(".sask").is_none());
}
