use postrinch_store::{ReadAs, SocialReplies};
use rinch::testing::TestApp;

use super::*;
use crate::social_test_world::{GENERAL, world};

/// Whether the panel shows the choice of where replies show.
fn shows_replies(app: &TestApp) -> bool {
    app.query("[aria-label=Replies]")
        .is_some_and(|chips| app.bounds(&chips).height > 0.0)
}

#[test]
fn where_replies_show_is_chosen_only_for_a_stream() {
    let w = world();
    let state = State::with(crate::appearance::Settings::default());
    let mut view = crate::social_edit::SocialEdit::new_view().draft;
    view.name = "Rust Audio".into();
    view.places
        .push(crate::social_test_world::to(GENERAL).place);
    let view = w.commands.save_social_view(&view).unwrap();
    state.social.views.set(w.commands.social_views().unwrap());
    state.social.open.set(view.id.clone());
    state.toggle_social_edit(&view.id);
    let mut app = TestApp::builder(move |__scope| {
        rsx! { div { style { {crate::ui::panel::CSS} } {social_panel(__scope, state)} } }
    })
    .size(500, 700)
    .mount();
    app.settle();
    assert!(shows_replies(&app), "a stream's");
    let text = app.text(".panel-body");
    assert!(
        text.contains("In threads") && text.contains("In the stream"),
        "{text}"
    );

    let chips = app.query_all("[aria-label=Replies] .view-chip");
    assert_eq!(chips.len(), 2);
    assert_eq!(
        chips[0].get_attribute("aria-checked").as_deref(),
        Some("true")
    );
    app.click_on(&chips[1]);
    app.settle();
    let edit = state.social.edit.get().unwrap();
    assert_eq!(edit.draft.replies, SocialReplies::Stream);

    state.change_social_edit(|e| e.draft.read_as = ReadAs::List);
    app.settle();
    assert!(!shows_replies(&app), "a list reads each thread whole");
}
