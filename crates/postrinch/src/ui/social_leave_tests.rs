//! The way out at the group panel's foot: asked first, sent once, and
//! closable while it is sent.

use postrinch_commands::SocialDirectoryGroup;
use rinch::testing::TestApp;

use super::*;
use crate::social_join::OFF;
use crate::ui::{social_directory, social_invites};

const ME: &str = "ada@home.example";
const SPEC: &str = "https://ofscp.example/api/groups/spec";
const SYNTH: &str = "https://sonic.example/api/groups/synth";
const OPEN: &str = "https://open.example/api/groups/open";

fn group(uri: &str, name: &str, standing: SocialGroupStanding) -> SocialDirectoryGroup {
    SocialDirectoryGroup {
        account: ME.into(),
        uri: uri.into(),
        name: name.into(),
        standing,
        group: None,
        channels: Vec::new(),
    }
}

fn at(uri: &str) -> GroupAt {
    GroupAt {
        account: ME.into(),
        uri: uri.into(),
    }
}

/// All channels and the group panel side by side, with a group the person
/// is in, one a sync could not confirm, and one they are not in.
fn window() -> (State, TestApp) {
    let state = State::with(crate::appearance::Settings::default());
    state.social.join.groups.set(Some(vec![
        group(
            SPEC,
            "OFSCP spec",
            SocialGroupStanding::Member {
                role: "member".into(),
                manage: false,
                moderate: false,
            },
        ),
        group(
            SYNTH,
            "Synth Makers",
            SocialGroupStanding::Unconfirmed {
                role: "member".into(),
            },
        ),
        group(
            OPEN,
            "Open House",
            SocialGroupStanding::Outside {
                policy: Some("open".into()),
            },
        ),
    ]));
    let mut app = TestApp::builder(move |__scope| {
        rsx! {
            div { style: "display: flex; height: 600px;",
                div { style: "flex: 1; min-width: 0;",
                    {social_directory::social_directory(__scope, state)}
                }
                div { style: "width: 420px; flex: none;",
                    {social_invites::group_panel(__scope, state)}
                }
            }
        }
    })
    .size(1200, 600)
    .mount();
    app.settle();
    (state, app)
}

fn shown(app: &TestApp, selector: &str) -> bool {
    app.query(selector).is_some() && app.bounds(selector).width > 0.0
}

/// The button in the asking foot that reads `text`.
fn asking_button(app: &TestApp, text: &str) -> NodeHandle {
    app.query_all(".sleave-asking button")
        .into_iter()
        .find(|b| app.text(b) == text)
        .unwrap_or_else(|| panic!("the asking foot's {text}"))
}

fn open(state: State, app: &mut TestApp, uri: &str) {
    state.toggle_group_panel(&at(uri));
    app.settle();
}

#[test]
fn each_group_the_person_is_in_or_kept_as_in_has_its_pencil() {
    let (_state, app) = window();
    let pencils = app.query_all(".sdir-edit");
    assert_eq!(pencils.len(), 2, "not on the group they are not in");
    assert_eq!(app.query_all(".sdir-pill.unsure").len(), 1);
}

#[test]
fn leave_asks_first_and_cancel_takes_it_back() {
    let (state, mut app) = window();
    open(state, &mut app, SPEC);
    assert_eq!(app.text(".panel-remove"), "Leave group");
    assert!(!shown(&app, ".sleave-asking"));
    app.click_on(".panel-remove");
    app.settle();
    assert!(shown(&app, ".sleave-asking"));
    assert!(!shown(&app, ".panel-remove"), "one foot at a time");
    assert!(app.text(".sleave-say").contains("Leave"));
    let cancel = asking_button(&app, "Cancel");
    app.click_on(&cancel);
    app.settle();
    assert!(!shown(&app, ".sleave-asking"));
    assert!(shown(&app, ".panel-remove"));
    assert!(
        !state.social.join.leave.is_sending(&at(SPEC)),
        "nothing sent"
    );
}

#[test]
fn leaving_without_sync_is_said_and_sends_nothing() {
    let (state, mut app) = window();
    open(state, &mut app, SPEC);
    app.click_on(".panel-remove");
    app.settle();
    let leave = asking_button(&app, "Leave");
    app.click_on(&leave);
    app.settle();
    let ui = state.social.join;
    assert_eq!(ui.invites.trouble.get().as_deref(), Some(OFF));
    assert!(!ui.leave.is_sending(&at(SPEC)));
    assert!(
        !shown(&app, ".sleave-asking"),
        "back to the panel's own foot"
    );
    assert!(ui.invites.is_of(&at(SPEC)), "the panel stays open");
}

#[test]
fn while_a_leave_is_sent_its_foot_stays_and_close_closes_the_panel() {
    let (state, mut app) = window();
    open(state, &mut app, SPEC);
    let ui = state.social.join;
    ui.leave.sending.update(|s| {
        s.insert(at(SPEC));
    });
    app.settle();
    assert!(shown(&app, ".sleave-asking"));
    let close = asking_button(&app, "Close");
    app.click_on(&close);
    app.settle();
    assert_eq!(ui.invites.open.get(), None);
    assert!(ui.leave.is_sending(&at(SPEC)), "the leave goes on");
}

#[test]
fn a_group_not_confirmed_offers_only_to_remove_it_and_says_why() {
    let (state, mut app) = window();
    open(state, &mut app, SYNTH);
    assert_eq!(app.text(".panel-remove"), "Remove from list");
    assert_eq!(app.query_all(".sleave-about").len(), 2);
    app.click_on(".panel-remove");
    app.settle();
    assert!(app.text(".sleave-say").contains("No one is told"));
    asking_button(&app, "Remove");
    assert!(
        app.query_all(".sleave-asking button")
            .into_iter()
            .all(|b| app.text(&b) != "Leave"),
        "no Leave beside Remove"
    );
}
