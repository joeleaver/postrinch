//! A shared screen on the call screen, as the calls mockup's "Screen
//! share" (12) shows it: the screen fills the stage, tagged at its right
//! with whose it is, and its sharer leads the strip below. The Share
//! button shows only where this build can share (`Screen::SUPPORTED`).
//! Laid out in the window's fonts, theme and sheets over the demo store
//! (`social_visual_checks.rs`).

use postrinch_calls::{CameraState, Screen};
use postrinch_commands::CallPowers;

use super::call_visual_window::OnStandup;
use super::social_visual_checks::*;
use crate::call_test_views::standup;

#[test]
fn a_shared_screen_fills_the_stage_its_sharer_first_in_the_strip() {
    let mut on = OnStandup::open(CallPowers::default());
    let mut people = standup();
    people[1] = people[1].clone().sharing();
    on.in_call(&people, 10);
    let app = &on.w.app;
    let focus = seen_at(app, ".cspk-focus");
    let shared = seen_at(app, ".cshared");
    within(shared, focus, "the screen");
    assert!(focus.width > 300.0, "filling the stage: {focus:?}");
    let strip = seen_at(app, ".cstrip");
    assert!(strip.y >= focus.y + focus.height - 1.0, "the strip under");
    let tag = reads_at(app, ".cshared-tag", "\u{2019}s screen");
    within(tag, shared, "the tag");
    assert!(
        tag.x > shared.x + shared.width / 2.0,
        "the tag at the right: {tag:?} in {shared:?}"
    );
    assert!(app.text(".cshared-tag").to_lowercase().contains("tom"));
    let ones = app.query_all(".cstrip-one");
    assert_eq!(ones.len(), 4, "everyone in the strip, oneself too");
    let first = app.text(&ones[0]).to_lowercase();
    assert!(first.contains("tom"), "the sharer first: {first}");
}

#[test]
fn share_shows_where_it_can_and_reads_stop_sharing_while_one_shares() {
    let mut on = OnStandup::open(CallPowers::default());
    on.in_call(&standup(), 10);
    let share = |on: &OnStandup| {
        let app = &on.w.app;
        app.query_all(".cctl-bar button").into_iter().find(|b| {
            let title = app.attribute(b, "title").unwrap_or_default();
            title.contains("Share your screen") || title.contains("Stop sharing")
        })
    };
    assert_eq!(share(&on).is_some(), Screen::SUPPORTED);
    let ui = on.w.state.social.call;
    ui.view.update(|v| {
        if let Some(v) = v {
            v.me.screen = CameraState::On;
        }
    });
    on.w.app.settle();
    if let Some(button) = share(&on) {
        reads(&on.w.app, &button, "Stop sharing");
    }
}
