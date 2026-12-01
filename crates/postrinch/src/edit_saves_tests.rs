use postrinch_commands::Commands;
use rinch::prelude::*;
use rinch::testing::TestApp;

use super::*;
use crate::social_edit::SocialEdit;

#[test]
fn only_the_last_change_is_due_and_only_until_it_is_saved() {
    let mut saves = Saves::default();
    assert!(!saves.waiting() && !saves.due(0));
    let (first, last) = (saves.change(), saves.change());
    assert!(saves.waiting());
    assert!(!saves.due(first) && saves.due(last));
    saves.all_saved();
    assert!(!saves.waiting() && !saves.due(last));
}

/// A window over a store of its own, and Mail's and Social's views in it.
fn window() -> (tempfile::TempDir, Commands, State, TestApp) {
    let dir = tempfile::tempdir().unwrap();
    let commands = Commands::new(postrinch_store::Store::open(dir.path()).unwrap());
    crate::actions::init(std::rc::Rc::new(commands.clone()), None);
    let state = State::with(crate::appearance::Settings::default());
    state.views.set(commands.views().unwrap());
    let app = TestApp::builder(move |__scope| {
        state.save_edits_as_they_come();
        rsx! { div {} }
    })
    .mount();
    (dir, commands, state, app)
}

fn change_both(state: State) {
    state.open_view(crate::views::FIRST);
    state.edit_view(crate::views::FIRST);
    state.change_edit(|v| v.name = "Letters".into());
    state.toggle_social_edit(postrinch_commands::HOME);
    state.change_social_edit(|e: &mut SocialEdit| e.draft.name = "Den".into());
}

fn names(commands: &Commands) -> (String, String) {
    let views = commands.views().unwrap();
    let mail = views
        .into_iter()
        .find(|e| e.view.key == crate::views::FIRST)
        .unwrap();
    let social = commands.social_view(postrinch_commands::HOME).unwrap();
    (mail.view.name, social.view.name)
}

#[test]
fn a_change_is_kept_when_its_moment_comes() {
    let (_dir, commands, state, mut app) = window();
    let before = names(&commands);
    change_both(state);
    assert_eq!(names(&commands), before);
    let due = state.view_edit.get().unwrap().saves.changes;
    state.save_due.set(due);
    let due = state.social.edit.get().unwrap().saves.changes;
    state.social.edit_due.set(due);
    app.settle();
    assert_eq!(names(&commands), ("Letters".into(), "Den".into()));
}

#[test]
fn closing_the_window_keeps_what_its_moment_had_not_come_for() {
    let (_dir, commands, state, app) = window();
    change_both(state);
    drop(app);
    assert_eq!(names(&commands), ("Letters".into(), "Den".into()));
}
