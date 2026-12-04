//! The window's keys, as a key press reaches them.

use rinch::testing::TestApp;

use postrinch_store::PlaceRef;

use super::*;
use crate::social_edit::SocialEdit;
use crate::social_test_world::{ADA, GENERAL, HELP, to, world};
use crate::ui::social_composer::{Target, social_composer};

/// Escape with the composer's "Posting to ▾" menu open closes the menu
/// alone: the view's panel beside it stays open until the next Escape.
#[test]
fn escape_closes_the_posting_to_menu_before_the_panel() {
    let w = world();
    let state = State::new();
    let mut view = SocialEdit::new_view().draft;
    view.name = "Rust Audio".into();
    for id in [GENERAL, HELP] {
        view.places.push(PlaceRef {
            account: ADA.into(),
            id: id.into(),
        });
    }
    let view = w.commands.save_social_view(&view).unwrap();
    state.social.views.set(w.commands.social_views().unwrap());
    state.social.open.set(view.id.clone());
    state.view.set(View::Social);
    let places = w.commands.social_places().unwrap();
    assert!(places.len() >= 2, "{places:?}");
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
        let places = places.clone();
        let choices = Memo::new(move || places.clone());
        let root = rsx! { div { {social_composer(__scope, state, composer, target, choices)} } };
        listen(root.clone(), state);
        root
    })
    .size(600, 400)
    .mount();
    state.toggle_social_edit(&view.id);
    app.settle();
    assert!(state.social_panel_open());

    app.click_on(".scomp-to-button");
    app.settle();
    let open = |app: &TestApp| app.query(".rinch-dropdown-menu--opened").is_some();
    assert!(open(&app), "the menu opens");
    app.press_key("Escape");
    app.settle();
    assert!(!open(&app), "the menu closes");
    assert!(state.social_panel_open(), "the panel stays open");

    app.press_key("Escape");
    app.settle();
    assert!(
        !state.social_panel_open(),
        "the next Escape closes the panel"
    );
}
