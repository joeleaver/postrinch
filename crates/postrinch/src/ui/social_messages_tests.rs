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

/// A name as the window shows it: isolated for bidirectional text.
fn i(name: &str) -> String {
    format!("\u{2068}{name}\u{2069}")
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
    assert_eq!(texts(&app, ".sdm-name"), [i("bob"), i("zoe")]);
    assert_eq!(
        texts(&app, ".sdm-address"),
        [i("@bob@far.example"), i("@zoe@far.example")]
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
    assert_eq!(texts(&app, ".sdm-name"), [i("Bob Tanaka"), i("zoe")]);
    assert_eq!(texts(&app, ".social-name"), [i("Bob Tanaka")]);
}

#[test]
fn the_head_is_about_the_one_chosen() {
    let state = messages();
    state.keep_conversation();
    let mut app = window(state);
    assert_eq!(texts(&app, ".social-name"), [i("bob")]);
    app.click_on("[title=\"zoe@far.example\"]");
    app.settle();
    assert_eq!(texts(&app, ".social-name"), [i("zoe")]);
    assert_eq!(app.query_all(".sdm-row.chosen").len(), 1);
    // Nothing is said between the head and the conversation.
    assert_eq!(texts(&app, ".sdm-about"), texts(&app, ".social-head"));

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
        [format!("{} \u{b7} online", i("@bob@far.example"))]
    );
    let out = account(ADA, NeedsSignIn);
    state.social.messages.accounts.set(vec![out]);
    app.settle();
    let notice = texts(&app, ".sdm-notice span");
    assert!(notice[0].starts_with("@ada@groups.example is signed out."));
    // What is kept of presence is of before.
    assert_eq!(texts(&app, ".social-sub"), [i("@bob@far.example")]);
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

/// Rinch lays text out with Parley, which draws nothing for the isolates
/// round a shown name: an isolated name takes exactly the room of its
/// letters, in Latin and in Hebrew, with an override inside it or not.
#[test]
fn an_isolated_name_takes_the_room_of_its_letters() {
    use postrinch_model::name_for_window;
    for raw in ["Ada Lovelace", "שלום עולם", "\u{202e}gnp.exe"] {
        let (plain, shown) = (raw.replace('\u{202e}', ""), name_for_window(raw));
        let mut app = TestApp::builder(move |__scope| {
            rsx! {
                div {
                    span { id: "plain", style: "display: inline-block", {plain.clone()} }
                    span { id: "shown", style: "display: inline-block", {shown.clone()} }
                }
            }
        })
        .size(600, 100)
        .mount();
        app.settle();
        let (plain, shown) = (app.bounds("#plain"), app.bounds("#shown"));
        assert!(plain.width > 10.0, "{raw:?} was laid out");
        assert!(
            (plain.width - shown.width).abs() < 0.01,
            "{raw:?}: {} wide plain, {} isolated",
            plain.width,
            shown.width
        );
    }
}

/// A conversation chosen that is not listed says so in its place.
#[test]
fn a_conversation_waited_for_says_so() {
    use crate::social_new_message::tests::account;
    use postrinch_store::SocialAccountState::Active;
    let state = messages();
    let accounts = state.social.messages.accounts;
    accounts.set(vec![account(ADA, Active)]);
    state.social.messages.accounts_known.set(true);
    state.choose_social_tab(Some(postrinch_store::PlaceRef {
        account: ADA.into(),
        id: "dm_new".into(),
    }));
    let mut app = TestApp::builder(move |__scope| {
        rsx! { div { style { {CSS} } {nobody(__scope, state)} } }
    })
    .size(600, 300)
    .mount();
    app.settle();
    assert_eq!(
        texts(&app, ".sdm-awaited"),
        ["Opening the conversation\u{2026}"]
    );
    accounts.set(Vec::new());
    app.settle();
    assert_eq!(
        texts(&app, ".sdm-awaited"),
        ["This conversation is no longer here: its account was removed."]
    );
}

/// Call in the head, as the mockup puts it, once the host is known to
/// take calls: it opens getting ready in the conversation, and the head
/// says how the last call there ended until it is dismissed.
#[test]
fn the_head_calls_where_the_host_takes_calls() {
    let state = messages();
    state.keep_conversation();
    let mut app = window(state);
    let shown = |app: &TestApp| {
        app.query(".sdm-call")
            .is_some_and(|c| app.bounds(c).width > 0.0)
    };
    assert!(!shown(&app), "not until the host is known to take calls");

    let ui = state.social.call;
    let place = place_ref(&state.open_conversation().unwrap());
    ui.takes.update(|t| {
        t.insert(place.clone(), true);
    });
    app.settle();
    assert!(shown(&app));
    app.click_on(".sdm-call");
    app.settle();
    assert_eq!(ui.ready.get(), Some(place.clone()), "getting ready to call");
    assert!(!shown(&app), "no second call while getting ready");

    ui.cancel();
    ui.ended.update(|e| {
        e.insert(place.clone(), "They declined the call.".into());
    });
    app.settle();
    assert_eq!(texts(&app, ".sdm-notice span"), ["They declined the call."]);
    app.click_on(".sdm-notice button");
    app.settle();
    assert!(texts(&app, ".sdm-notice span").is_empty());
    assert!(shown(&app));
}
