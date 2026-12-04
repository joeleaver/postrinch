use rinch::testing::TestApp;

use super::*;
use crate::state::View;
use crate::ui::social_test_window::{Window, at, row_at};

const BOB: &str = "bob@far.example";

#[test]
fn a_menu_opens_above_only_where_it_would_be_cut_off_below() {
    assert!(!opens_above(500.0, 300.0));
    assert!(opens_above(500.0, 20.0));
    // A short list: the side with more room.
    assert!(!opens_above(10.0, 60.0));
}

fn bar(n: i64) -> String {
    format!("{} .smsg-tools", row_at(n))
}

/// Press ⋯ of message `n`, once the mouse is over it.
fn press_more(app: &mut TestApp, n: i64) {
    app.hover(row_at(n).as_str());
    app.settle();
    let more = format!("{} [title=More]", row_at(n));
    app.click_on(more.as_str());
    app.settle();
}

/// The messages, `replied` with two replies.
fn messages(replied: Option<i64>) -> Vec<Shown> {
    let mut all: Vec<Shown> = (0..40).map(|n| at(n, BOB)).collect();
    if let Some(n) = replied {
        all[n as usize].item.replies = 2;
    }
    all
}

#[test]
fn the_room_around_a_toolbar_is_that_in_its_list_as_scrolled() {
    let mut w = Window::open(messages(None));
    for top in [400.0, 480.0] {
        w.scroll_to(top);
        let n = (0..40).find(|n| w.y(*n) > 100.0).unwrap();
        w.app.hover(row_at(n).as_str());
        w.app.settle();
        let handle = w.app.handle(bar(n).as_str());
        let (over, under) = room_around(&handle).expect("it is in a list");
        assert!(over > 0.0 && under > 0.0, "{over} over, {under} under");
        // The same as on screen.
        let on_screen = w.app.bounds(bar(n).as_str());
        let list = w.app.bounds(".sstream-scroll");
        assert!((on_screen.y - list.y - over).abs() < 1.0, "{over} over");
        let end = list.y + list.height - on_screen.y - on_screen.height;
        assert!((end - under).abs() < 1.0, "{under} under");
    }
}

#[test]
fn a_toolbar_in_no_list_has_no_room_to_tell() {
    let app = TestApp::mount(|__scope| rsx! { div { div { class: "smsg-tools" } } });
    assert_eq!(room_around(&app.handle(".smsg-tools")), None);
}

#[test]
fn a_menu_near_the_lists_end_opens_above_and_stays_so_drawn_again() {
    let mut w = Window::open(messages(None));
    press_more(&mut w.app, 39);
    let class = |w: &Window| w.app.attribute(bar(39).as_str(), "class");
    let above = Some("smsg-tools open above".to_owned());
    assert_eq!(class(&w), above);
    let drawn = w.app.handle(row_at(39).as_str()).node_id();
    // Its message has replies now.
    w.show(messages(Some(39)));
    let now = w.app.handle(row_at(39).as_str()).node_id();
    assert_ne!(now, drawn, "it was drawn again");
    assert_eq!(class(&w), above);
    assert!(w.app.query(".smsg-menu").is_some());
}

#[test]
fn a_menu_near_the_lists_top_opens_below() {
    let mut w = Window::open(messages(None));
    w.scroll_to(0.0);
    press_more(&mut w.app, 1);
    let class = w.app.attribute(bar(1).as_str(), "class");
    assert_eq!(class.as_deref(), Some("smsg-tools open"));
}

/// The person's own message `n`, which its provider takes edits to until
/// `until_ms`.
fn own_until(n: i64, until_ms: i64) -> Shown {
    let mut own = at(n, crate::social_test_world::ADA);
    let until = jiff::Timestamp::from_millisecond(until_ms)
        .unwrap()
        .to_string();
    own.item.message.message["permissions"] = serde_json::json!({ "editUntil": until });
    own
}

fn pencil_of(w: &mut Window, n: i64) -> bool {
    w.app.hover(row_at(n).as_str());
    w.app.settle();
    w.app
        .query(format!("{} [title=Edit]", row_at(n)).as_str())
        .is_some()
}

#[test]
fn the_pencil_goes_when_the_edit_window_closes() {
    // Long enough for the window to open first, on a busy machine too.
    let closes = jiff::Timestamp::now().as_millisecond() + 4_000;
    let later = closes + 3_600_000;
    let mut w = Window::open(vec![own_until(0, closes), own_until(1, later)]);
    assert!(pencil_of(&mut w, 0), "offered while the window is open");
    assert!(pencil_of(&mut w, 1));
    // Nothing else changes in the window when it closes.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while pencil_of(&mut w, 0) {
        assert!(std::time::Instant::now() < deadline, "the pencil stayed");
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert!(
        jiff::Timestamp::now().as_millisecond() >= closes,
        "not before it closed"
    );
    assert!(pencil_of(&mut w, 1), "another's window is still open");
}

#[test]
fn no_pencil_once_the_edit_window_has_passed() {
    let now = jiff::Timestamp::now().as_millisecond();
    let mut w = Window::open(vec![own_until(0, now - 1), at(1, BOB)]);
    assert!(!pencil_of(&mut w, 0));
    // Another's message is never edited here.
    assert!(!pencil_of(&mut w, 1));
}

/// Escape closes a message's menu, ☺'s or ⋯'s, as a click elsewhere does.
#[test]
fn escape_closes_a_messages_menu() {
    let mut w = Window::open(messages(None));
    w.state.view.set(View::Social);
    press_more(&mut w.app, 39);
    assert!(w.app.query(".smsg-menu").is_some());
    w.app.press_key("Escape");
    w.app.settle();
    assert!(w.app.query(".smsg-menu").is_none(), "closed");
    assert_eq!(w.state.social.stream.menu.get(), None);
}

/// The unkept-replies mockup: a reply whose thread begins further back
/// sits in, under a line that opens its thread.
#[test]
fn a_reply_shown_apart_sits_in_under_a_line_that_opens_its_thread() {
    let mut all = messages(None);
    all[38].item.apart = true;
    let mut w = Window::open(all);
    let apart = w.app.bounds(format!("{} .smsg", row_at(38)).as_str());
    let other = w.app.bounds(format!("{} .smsg", row_at(39)).as_str());
    assert!(
        (apart.x - other.x - 28.0).abs() < 1.0,
        "{} {}",
        apart.x,
        other.x
    );
    let line = format!("{} .smsg-above", row_at(38));
    assert_eq!(
        w.app.text(line.as_str()),
        "\u{21a9} in a thread further back"
    );
    assert!(
        w.app
            .query(format!("{} .smsg-above", row_at(39)).as_str())
            .is_none()
    );
    w.app.click_on(line.as_str());
    w.app.settle();
    let open = w.state.social.stream.thread.get();
    assert_eq!(open.map(|t| t.id), Some("m38".to_owned()));
}

/// In Messages, an account signed out has no composer to edit in: ✎ is
/// not offered until it signs in again.
#[test]
fn no_pencil_while_the_account_is_signed_out() {
    use postrinch_commands::MESSAGES;
    use postrinch_store::SocialAccountState;

    use crate::social_new_message::tests::account;
    use crate::social_test_world::ADA;
    use crate::social_ui::place_ref;

    let later = jiff::Timestamp::now().as_millisecond() + 3_600_000;
    let mut w = Window::open(Vec::new());
    let state = w.state;
    // Ada's conversation with Bob, open in Messages.
    let world = crate::social_test_world::world();
    state
        .social
        .views
        .set(world.commands.social_views().unwrap());
    let bob = crate::social_messages::tests::with("dm_bob", BOB).place;
    state.social.open.set(MESSAGES.into());
    state
        .social
        .places
        .set((MESSAGES.into(), vec![bob.clone()]));
    state.social.tab.set(Some(place_ref(&bob)));
    let accounts = state.social.messages.accounts;
    accounts.set(vec![account(ADA, SocialAccountState::Active)]);
    let mut loaded = crate::ui::social_test_window::stream(state, vec![own_until(0, later)]);
    loaded.view = MESSAGES.into();
    loaded.tab = Some(place_ref(&bob));
    w.load(loaded);
    assert!(pencil_of(&mut w, 0));
    accounts.set(vec![account(ADA, SocialAccountState::NeedsSignIn)]);
    assert!(!pencil_of(&mut w, 0), "nothing to edit it in");
    accounts.set(vec![account(ADA, SocialAccountState::Active)]);
    assert!(pencil_of(&mut w, 0), "back once signed in");
}

/// Escape on an edit: an unchanged one stops at once; a changed one asks,
/// and Escape then is the question's, which keeps editing.
#[test]
fn escape_on_an_edit_asks_only_when_it_changed() {
    let later = jiff::Timestamp::now().as_millisecond() + 3_600_000;
    let mut w = Window::open(vec![own_until(0, later)]);
    w.state.view.set(View::Social);
    let composer = w.state.social.stream.composer;
    let edit = |w: &mut Window| {
        assert!(pencil_of(w, 0));
        w.app
            .click_on(format!("{} [title=Edit]", row_at(0)).as_str());
        w.app.settle();
        assert!(composer.editing.get().is_some());
    };
    edit(&mut w);
    w.app.press_key("Escape");
    w.app.settle();
    assert!(
        composer.editing.get().is_none(),
        "unchanged: stopped at once"
    );

    edit(&mut w);
    composer.typed("hi, and more".into());
    w.app.settle();
    w.app.press_key("Escape");
    w.app.settle();
    assert!(composer.stopping.get(), "changed: it asks");
    w.app.press_key("Escape");
    w.app.settle();
    assert!(!composer.stopping.get(), "Escape answers the question");
    assert!(composer.editing.get().is_some(), "and keeps editing");
    assert_eq!(composer.text.get(), "hi, and more");
}

/// Marking a message read changes nothing it shows, so its row is not
/// drawn again: a menu open on it stays open, on the same row.
#[test]
fn a_row_marked_read_keeps_its_open_menu() {
    let unread = |read: bool| {
        let mut all = messages(None);
        all[39].item.message.unread = !read;
        all[39].item.newest_unread_reply = None;
        all
    };
    let mut w = Window::open(unread(false));
    press_more(&mut w.app, 39);
    assert!(w.app.query(".smsg-menu").is_some());
    let drawn = w.app.handle(row_at(39).as_str()).node_id();
    w.show(unread(true));
    let now = w.app.handle(row_at(39).as_str()).node_id();
    assert_eq!(now, drawn, "the same row, not drawn again");
    assert!(w.app.query(".smsg-menu").is_some(), "the menu stays open");
}
