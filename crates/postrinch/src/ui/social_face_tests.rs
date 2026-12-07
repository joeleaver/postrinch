//! Faces where the window shows people: their picture once it is here, the
//! letter until then and where there is none.

use rinch::testing::TestApp;

use crate::social_faces::tests::shown;
use crate::ui::social_test_window::{Window, at, row_at};

const BOB: &str = "bob@far.example";
const ZOE: &str = "zoe@far.example";

fn letter(app: &TestApp, face: &str) -> String {
    app.text(face).trim().to_owned()
}

#[test]
fn a_message_shows_its_authors_picture_and_the_letter_until_then() {
    let mut w = Window::open(vec![at(0, BOB), at(1, ZOE)]);
    let (bob, zoe) = (
        format!("{} .smsg-av", row_at(0)),
        format!("{} .smsg-av", row_at(1)),
    );
    assert_eq!(letter(&w.app, &bob), "B");
    assert!(w.app.query(&format!("{bob} .sface-pic")).is_none());

    let src = shown(w.state.social.faces, BOB, "face-test-stream");
    w.app.settle();
    let picture = w
        .app
        .query(&format!("{bob} .sface-pic"))
        .expect("Bob's picture on his face");
    assert_eq!(picture.get_attribute("src").as_deref(), Some(src.as_str()));
    assert_eq!(letter(&w.app, &bob), "", "the picture, not the letter");
    // Zoe has none: her letter stays.
    assert!(w.app.query(&format!("{zoe} .sface-pic")).is_none());
    assert_eq!(letter(&w.app, &zoe), "Z");
}
