//! Social mode laid out in a window of its own, off screen.

use postrinch_commands::{ALL_CHANNELS, HOME, MESSAGES};
use rinch::testing::TestApp;

use super::*;
use crate::social_test_world::{World, world};

/// A window `width` wide showing Home.
fn window(width: u32) -> (World, State, TestApp) {
    let w = world();
    let state = State::with(crate::appearance::Settings::default());
    state.social.views.set(w.commands.social_views().unwrap());
    state.social.open.set(HOME.into());
    let mut app = TestApp::builder(move |__scope| {
        rsx! {
            div { style: "display: flex; height: 700px;",
                style { {crate::ui::panel::CSS} {CSS} }
                style { ".panes { flex: 1; display: flex; min-width: 0; } .sidebar { width: 200px; flex: none; }" }
                {social(__scope, state)}
            }
        }
    })
    .size(width, 700)
    .mount();
    app.settle();
    (w, state, app)
}

fn shown(app: &TestApp, selector: &str) -> bool {
    app.query(selector).is_some() && app.bounds(selector).width > 0.0
}

#[test]
fn the_panel_has_the_right_pane_and_the_view_the_lists_width_beside_it() {
    let (_w, state, mut app) = window(1400);
    let all = app.bounds(".social-open").width;
    assert!(!shown(&app, ".view-panel"));
    state.toggle_social_edit(HOME);
    app.settle();
    let open = app.bounds(".social-open");
    let panel = app.bounds(".view-panel");
    assert_eq!(open.width, state.list_width.get());
    assert!(panel.x >= open.x + open.width && panel.width > 300.0);
    state.finish_social_edit();
    app.settle();
    assert!(!shown(&app, ".view-panel"));
    assert_eq!(app.bounds(".social-open").width, all);
}

#[test]
fn a_narrow_window_shows_the_panel_alone() {
    let (_w, state, mut app) = window(800);
    // Off screen nothing measures the pane, as a frame on screen does.
    state.social.messages.narrow.set(true);
    state.toggle_social_edit(HOME);
    app.settle();
    assert!(shown(&app, ".view-panel") && !shown(&app, ".social-open"));
    state.finish_social_edit();
    app.settle();
    assert!(shown(&app, ".social-open"));
}

#[test]
fn messages_keeps_its_list_beside_the_panel() {
    let (_w, state, mut app) = window(1400);
    state.toggle_social_edit(MESSAGES);
    app.settle();
    assert!(shown(&app, ".view-panel") && shown(&app, ".sdm-list"));
    assert!(!shown(&app, ".social-pane"));
}

#[test]
fn a_new_view_has_nothing_to_show_until_it_is_named() {
    let (_w, state, mut app) = window(1400);
    state.new_social_view();
    app.settle();
    assert!(shown(&app, ".social-unmade"));
    state.change_social_edit(|e| e.draft.name = "Spec".into());
    state.keep_social_edit();
    app.settle();
    assert!(shown(&app, ".view-panel") && !shown(&app, ".social-unmade"));
    assert!(shown(&app, ".social-pane"));
}

#[test]
fn with_no_account_each_view_says_how_to_add_one() {
    let (_w, state, mut app) = window(1400);
    // Not known yet: nothing is said.
    assert!(!shown(&app, ".sdm-nobody"));
    state.social.messages.accounts_known.set(true);
    app.settle();
    assert!(shown(&app, ".sdm-nobody"));
    assert!(
        app.text(".sdm-nobody")
            .contains("No groups and messages account yet")
    );
    app.click_on(".sdm-nobody .social-btn");
    app.settle();
    assert!(state.social.accounts.add.step.get().is_some());
    // All channels has nothing to browse without one.
    state.social.open.set(ALL_CHANNELS.into());
    app.settle();
    assert!(shown(&app, ".sdm-nobody"));
    // Messages says so its own way.
    state.social.open.set(MESSAGES.into());
    app.settle();
    assert!(
        !app.text(".social-main")
            .contains("No groups and messages account yet")
    );
}
