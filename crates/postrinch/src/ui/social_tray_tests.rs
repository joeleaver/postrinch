use std::time::Duration;

use postrinch_store::DraftMedia;
use rinch::testing::TestApp;

use super::*;
use crate::social_test_world::{GENERAL, file, to, world};
use crate::state::State;
use crate::ui::social_composer::{Target, social_composer};

/// A composer for #general, shown.
fn shown(state: State, composer: Composer) -> TestApp {
    TestApp::builder(move |__scope| {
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
    .mount()
}

/// ✕ on a tile gives the text its focus back, so that Ctrl+V pastes the
/// next file without a click first.
#[test]
fn taking_a_file_out_gives_the_text_its_focus_back() {
    let state = State::new();
    let composer = state.social.stream.composer;
    let mut app = shown(state, composer);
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

/// A tile keeps its own copy of its file ([`row`]) for as long as it is
/// shown. Taken out, the tile goes with what it kept: a picture held for it
/// is let go, and the store may collect its bytes.
#[test]
fn a_tile_taken_out_lets_go_of_its_picture() {
    let w = world();
    let state = State::new();
    let composer = state.social.stream.composer;
    let mut app = shown(state, composer);
    let blob = w.store.put_social_kept_bytes(b"a picture").unwrap();
    let picture = TrayItem {
        media: DraftMedia::Kept {
            blob: blob.clone(),
            name: "a.png".into(),
            mime: Some("image/png".into()),
        },
        kind: TrayKind::Picture,
        hold: Some(w.store.hold_social_kept(&blob)),
        ..file("a")
    };
    composer.tray.update(|t| t.push(composer.numbered(picture)));
    app.settle();
    assert_eq!(w.store.collect_garbage(Duration::ZERO).unwrap(), 0, "held");
    app.click_on(".satt-rm");
    app.settle();
    assert!(composer.tray.with(Vec::is_empty));
    assert_eq!(w.store.collect_garbage(Duration::ZERO).unwrap(), 1);
}
