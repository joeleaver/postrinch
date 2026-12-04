use rinch::testing::TestApp;

use super::*;
use crate::social_test_world::{GENERAL, file, to};
use crate::state::State;
use crate::ui::social_composer::{Target, social_composer};

/// ✕ on a tile gives the text its focus back, so that Ctrl+V pastes the
/// next file without a click first.
#[test]
fn taking_a_file_out_gives_the_text_its_focus_back() {
    let state = State::new();
    let composer = state.social.stream.composer;
    let mut app = TestApp::builder(move |__scope| {
        let target = Memo::new(|| {
            Some(Target {
                to: to(GENERAL),
                label: "general".into(),
                placeholder: "Message # general".into(),
                answering: None,
                replying: None,
            })
        });
        let choices = Memo::new(Vec::new);
        rsx! { div { {social_composer(__scope, state, composer, target, choices)} } }
    })
    .size(600, 400)
    .mount();
    composer
        .tray
        .update(|t| t.extend([composer.numbered(file("a")), composer.numbered(file("b"))]));
    app.settle();
    app.click_on(".satt-rm");
    app.settle();
    assert_eq!(composer.tray.with(Vec::len), 1, "one was taken out");
    let focused = app.focused().and_then(|el| el.tag_name());
    assert_eq!(focused.as_deref(), Some("textarea"));
}
