//! Messages laid out in a window of its own, off screen.

use postrinch_commands::MESSAGES;
use rinch::testing::TestApp;

use super::*;
use crate::social_messages::tests::{ADA, BOB, last, messages};
use crate::social_people::{Known, key};

fn window(state: State) -> TestApp {
    let mut app = TestApp::builder(move |__scope| {
        rsx! {
            div { style: "display: flex; height: 400px;",
                style { {CSS} }
                {messages_list(__scope, state)}
                {conversation_head(__scope, state)}
            }
        }
    })
    .size(1000, 400)
    .mount();
    app.settle();
    app
}

fn texts(app: &TestApp, selector: &str) -> Vec<String> {
    app.query_all(selector)
        .iter()
        .map(|node| node.text_content().unwrap_or_default())
        .collect()
}

#[test]
fn it_lists_people_by_name_with_what_was_last_said() {
    let state = messages();
    state.social.conversations.update(|list| {
        let bob = &mut list.as_mut().unwrap()[0];
        bob.last = Some(last("see you there", true));
        bob.place.unread = 2;
    });
    let mut app = window(state);
    assert_eq!(texts(&app, ".sdm-name"), ["bob", "zoe"]);
    assert_eq!(
        texts(&app, ".sdm-address"),
        ["@bob@far.example", "@zoe@far.example"]
    );
    assert_eq!(texts(&app, ".sdm-last"), ["You: see you there", ""]);
    assert_eq!(app.query_all(".sdm-row.unread").len(), 1);

    // Bob's profile is read: the row and the head take his name up.
    state.keep_conversation();
    let known = Known {
        name: Some("Bob Tanaka".into()),
        bio: None,
        presence: None,
    };
    state
        .social
        .people
        .update(|p| drop(p.insert(key(ADA, BOB), known)));
    app.settle();
    assert_eq!(texts(&app, ".sdm-name"), ["Bob Tanaka", "zoe"]);
    assert_eq!(texts(&app, ".social-name"), ["Bob Tanaka"]);
}

#[test]
fn the_head_is_about_the_one_chosen() {
    let state = messages();
    state.keep_conversation();
    let mut app = window(state);
    assert_eq!(texts(&app, ".social-name"), ["bob"]);
    app.click_on("[title=\"zoe@far.example\"]");
    app.settle();
    assert_eq!(texts(&app, ".social-name"), ["zoe"]);
    assert_eq!(app.query_all(".sdm-row.chosen").len(), 1);
    // The conversation starts right under the head: nothing between them.
    assert_eq!(
        app.bounds(".sdm-about").height,
        app.bounds(".social-head").height
    );

    // Another view open: there is no head to show.
    assert_eq!(state.social.open.get(), MESSAGES);
    state.social.open.set(postrinch_commands::HOME.into());
    app.settle();
    assert!(texts(&app, ".social-name").is_empty());
}

#[test]
fn signed_out_it_says_so_and_offers_to_sign_in() {
    use crate::social_new_message::tests::account;
    use postrinch_ofscp::ofscp_core::wire::Availability;
    use postrinch_store::SocialAccountState::{Active, NeedsSignIn};
    let state = messages();
    let online = Known {
        presence: Some(Availability::Online),
        ..Known::default()
    };
    state.social.people.set([(key(ADA, BOB), online)].into());
    state
        .social
        .messages
        .accounts
        .set(vec![account(ADA, Active)]);
    state.keep_conversation();
    let mut app = window(state);
    assert!(texts(&app, ".sdm-notice").is_empty());
    assert_eq!(
        texts(&app, ".social-sub"),
        ["@bob@far.example \u{b7} online"]
    );
    let out = account(ADA, NeedsSignIn);
    state.social.messages.accounts.set(vec![out]);
    app.settle();
    let notice = texts(&app, ".sdm-notice span");
    assert!(notice[0].starts_with("@ada@groups.example is signed out."));
    // What is kept of presence is of before.
    assert_eq!(texts(&app, ".social-sub"), ["@bob@far.example"]);
}

#[test]
fn with_nobody_yet_it_offers_to_write() {
    use crate::social_new_message::tests::account;
    use postrinch_store::SocialAccountState::Active;
    let state = messages();
    state
        .social
        .messages
        .accounts
        .set(vec![account(ADA, Active)]);
    state.social.conversations.set(Some(Vec::new()));
    state.social.places.set((MESSAGES.into(), Vec::new()));
    let mut app = window(state);
    assert_eq!(texts(&app, ".sdm-none"), ["Nobody yet."]);
    app.click_on("[title=\"New message\"]");
    app.settle();
    assert!(state.social.messages.picking.get());
}
