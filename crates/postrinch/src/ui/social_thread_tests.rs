//! The thread laid out in a window of its own, off screen: where it is
//! scrolled to as its replies come and go.

use rinch::testing::TestApp;

use super::*;
use crate::social_test_world::{ADA, World, world};
use crate::ui::social_test_window::{at, stream};

const BOB: &str = "bob@far.example";

struct Window {
    app: TestApp,
    state: State,
    world: World,
}

impl Window {
    /// A thread of message 0 with `replies`, scrolled to its top.
    fn open(replies: Vec<Shown>) -> Self {
        let world = world();
        let state = State::new();
        state.social.open.set("v".into());
        let app = TestApp::builder(move |__scope| {
            let composer = state.social.stream.thread_composer;
            rsx! {
                div { style: "display: flex; height: 400px;",
                    style { {CSS} {crate::ui::social_message::CSS} }
                    {social_thread(__scope, state, composer)}
                }
            }
        })
        .size(400, 400)
        .mount();
        let mut window = Self { app, state, world };
        window.show(replies);
        let top = window.list().scroll_top();
        assert!(top > 100.0, "it opens at the newest");
        window.app.wheel_on(".sthread-scroll", 0.0, -top);
        window.app.settle();
        assert_eq!(window.list().scroll_top(), 0.0);
        window
    }

    fn show(&mut self, replies: Vec<Shown>) {
        self.show_from(at(0, BOB), replies);
    }

    fn show_from(&mut self, root: Shown, replies: Vec<Shown>) {
        let view = self.world.view();
        let places = self.world.commands.social_view_places(&view).unwrap();
        let mut loaded = stream(self.state, vec![root.clone()]);
        loaded.thread = Some(LoadedThread {
            at: MessageAt::of(&root.item),
            place: places[0].clone(),
            root,
            replies,
        });
        self.state.social.stream.loaded.set(Some(loaded));
        self.app.settle();
    }

    fn list(&self) -> NodeHandle {
        self.app.query(".sthread-scroll").unwrap()
    }
}

/// Replies up to `until`, the one numbered `own` the person's.
fn replies(until: i64, own: i64) -> Vec<Shown> {
    (1..until)
        .map(|n| at(n, if n == own { ADA } else { BOB }))
        .collect()
}

#[test]
fn the_persons_own_reply_becoming_the_newest_again_moves_nothing() {
    let mut w = Window::open(replies(30, 28));
    // The newest went away.
    w.show(replies(29, 28));
    assert_eq!(w.list().scroll_top(), 0.0);
}

#[test]
fn the_persons_own_new_reply_goes_to_the_end_and_anothers_does_not() {
    let mut w = Window::open(replies(30, 0));
    w.show(replies(31, 0));
    assert_eq!(w.list().scroll_top(), 0.0);
    w.show(replies(32, 31));
    let list = w.list();
    let left = list.scroll_height() - list.client_height() - list.scroll_top();
    assert!(left < 12.0, "{left}");
}

/// The unkept-replies mockup: a thread that begins further back says so
/// above what is held, offers to look further back, and says while it
/// does; a reply to a reply names whom it answers.
#[test]
fn a_thread_that_begins_further_back_says_so_and_offers_to_look() {
    let mut w = Window::open(replies(30, 0));
    assert!(w.app.query(".sthread-start").is_none(), "a whole thread");
    let mut root = at(0, BOB);
    root.item.apart = true;
    let mut answers = at(1, BOB);
    answers.answering = Some("priya".into());
    w.show_from(root.clone(), vec![answers]);
    assert!(
        w.app
            .text(".sthread-start")
            .contains("Started further back")
    );
    assert_eq!(w.app.text(".sthread-look"), "Look further back");
    assert_eq!(w.app.text(".smsg-above"), "\u{21a9} to priya");

    let from = MessageAt::of(&root.item);
    let seeking = |state| {
        Some(crate::social_thread_start::Seek {
            thread: from.clone(),
            state,
            pages: 0,
        })
    };
    use crate::social_thread_start::Seeking;
    w.state.social.stream.seek.set(seeking(Seeking::Looking));
    w.app.settle();
    assert_eq!(w.app.text(".sthread-seek"), "Looking further back\u{2026}");
    assert!(
        w.app.query(".sthread-look").is_none(),
        "nothing to press meanwhile"
    );
    w.state
        .social
        .stream
        .seek
        .set(seeking(Seeking::Failed { retry: true }));
    w.app.settle();
    assert_eq!(w.app.text(".sthread-look"), "Try again");
    w.state.social.stream.seek.set(seeking(Seeking::Gone));
    w.app.settle();
    assert!(w.app.query(".sthread-look").is_none());
    // A page that comes once the thread is closed ends the look.
    let place = crate::social_ui::place_ref(
        &w.world
            .commands
            .social_view_places(&w.world.view())
            .unwrap()[0],
    );
    let page = crate::social_stream_older::Answer::Page {
        shown: 0,
        more: true,
    };
    w.state.social.stream.seek.set(seeking(Seeking::Looking));
    w.state.social.stream.thread.set(Some(from.clone()));
    let failed = crate::social_stream_older::Answer::Failed { retry: true };
    w.state
        .thread_page_came(from.clone(), place.clone(), failed);
    assert_eq!(
        w.state.social.stream.seek.get(),
        seeking(Seeking::Failed { retry: true }),
        "while it is open, a page goes on with the look"
    );
    w.state.social.stream.seek.set(seeking(Seeking::Looking));
    w.state.social.stream.thread.set(None);
    w.state.thread_page_came(from.clone(), place, page);
    assert_eq!(w.state.social.stream.seek.get(), None);
}

/// A thread in Messages whose account is signed out says so where its
/// composer would be, as the stream does.
#[test]
fn a_thread_signed_out_says_sign_in_to_write() {
    use postrinch_commands::MESSAGES;
    use postrinch_store::SocialAccountState;

    use crate::social_new_message::tests::account;
    use crate::social_ui::place_ref;

    let world = world();
    let state = State::new();
    // Ada's conversation with Bob, open in Messages, with a thread open.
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
    accounts.set(vec![account(ADA, SocialAccountState::NeedsSignIn)]);
    let root = at(0, BOB);
    let mut loaded = stream(state, vec![root.clone()]);
    loaded.view = MESSAGES.into();
    loaded.tab = Some(place_ref(&bob));
    loaded.thread = Some(LoadedThread {
        at: MessageAt::of(&root.item),
        place: bob,
        root,
        replies: Vec::new(),
    });
    state.social.stream.loaded.set(Some(loaded));
    let mut app = TestApp::builder(move |__scope| {
        let composer = state.social.stream.thread_composer;
        rsx! {
            div { style: "display: flex; height: 400px;",
                style { {CSS} {crate::ui::social_message::CSS} }
                {social_thread(__scope, state, composer)}
            }
        }
    })
    .size(400, 400)
    .mount();
    app.settle();
    assert!(app.text(".sdm-off").starts_with("Sign in to write to"));
    assert!(
        app.query(".scomp-text").is_none(),
        "no composer to write in"
    );
    accounts.set(vec![account(ADA, SocialAccountState::Active)]);
    app.settle();
    assert!(app.query(".sdm-off").is_none(), "gone once signed in");
}

/// All channels pressed while a channel opened from it showed a thread: a
/// reload of that channel answering late is not what is open, so its
/// thread is not shown beside the groups.
#[test]
fn a_late_load_after_all_channels_is_pressed_shows_no_thread() {
    use postrinch_commands::ALL_CHANNELS;

    use crate::social_test_world::{GENERAL, to};

    let mut w = Window::open(replies(30, 0));
    assert!(w.app.text(".sthread-scroll").contains("hi"));
    let mut late = w.state.social.stream.loaded.get().expect("loaded");
    late.view = ALL_CHANNELS.into();
    late.tab = Some(to(GENERAL).place);
    w.state.show_social_view(ALL_CHANNELS);
    w.state.social.stream.loaded.set(Some(late));
    w.app.settle();
    assert_eq!(w.app.text(".sthread-scroll"), "", "no thread shown");
}
