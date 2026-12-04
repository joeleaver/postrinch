//! Home's list of posts and the reader beside it, in Social laid out in a
//! window of its own, off screen.

use postrinch_commands::{HOME, SocialItem};
use rinch::testing::TestApp;
use serde_json::json;

use super::*;
use crate::social_stream::PAGE;
use crate::social_stream_shown::Shown;
use crate::social_test_world::{GENERAL, HELP, World, message, world};
use crate::state::View;
use crate::ui::{
    social, social_media, social_message, social_post_card, social_reader, social_reader_post,
    social_stream, social_thread,
};

const BOB: &str = "bob@a.example";
const WHEN: i64 = 1_700_000_000_000;

/// Article `n` by Bob, `n` minutes after [`WHEN`], in `place`.
fn article(n: i64, place: &str) -> Shown {
    let id = format!("a{n}");
    let mut m = message(place, &id, BOB, WHEN + n * 60_000);
    m.kind = "article".into();
    m.message = json!({
        "id": id,
        "type": "article",
        "title": format!("Article {n}"),
        "summary": format!("What {n} says."),
    });
    Shown {
        item: SocialItem {
            message: m,
            posted: true,
            replies: 0,
            pending: None,
            apart: false,
            newest_unread_reply: None,
            quote: None,
        },
        html: String::new(),
        place: None,
        media: Vec::new(),
        answering: None,
    }
}

/// Articles 1 to `n`, oldest first, as loaded, the first read.
fn articles(n: i64) -> Vec<Shown> {
    let mut out: Vec<Shown> = (1..=n)
        .map(|i| article(i, if i % 2 == 0 { HELP } else { GENERAL }))
        .collect();
    if let Some(first) = out.first_mut() {
        first.item.message.unread = false;
    }
    out
}

struct Window {
    _w: World,
    state: State,
    app: TestApp,
}

impl Window {
    /// Social open on Home, nothing loaded for it yet.
    fn open() -> Self {
        let w = world();
        let state = State::with(crate::appearance::Settings::default());
        state.social.views.set(w.commands.social_views().unwrap());
        let places = w.commands.social_view_places(HOME).unwrap();
        state.social.open.set(HOME.into());
        state.social.places.set((HOME.into(), places));
        state.view.set(View::Social);
        let mut app = TestApp::builder(move |__scope| {
            rsx! {
                div { style: "display: flex; height: 600px;",
                    style { {crate::ui::panel::CSS} {social::CSS} {social_stream::CSS} {social_message::CSS} {social_media::CSS} {CSS} }
                    style { {social_reader::CSS} {social_reader_post::CSS} {social_post_card::CSS} {social_thread::CSS} }
                    style { ".panes { flex: 1; display: flex; min-width: 0; } .sidebar { width: 200px; flex: none; }" }
                    {social::social(__scope, state)}
                }
            }
        })
        .size(1400, 600)
        .mount();
        app.settle();
        Self { _w: w, state, app }
    }

    /// Home loaded with `messages`, as asked for now; `older` when the store
    /// holds more.
    fn load(&mut self, messages: Vec<Shown>, older: bool) {
        let stream = self.state.social.stream;
        let places = self.state.social.places.get().1;
        let loaded = Loaded {
            view: HOME.into(),
            tab: None,
            whole: false,
            messages,
            older,
            ask: None,
            limit: stream.limit.get(),
            at: stream.older.with(|o| o.wants().at),
            places,
            thread: None,
            list: true,
            replies: Default::default(),
            kept: None,
        };
        stream.loaded.set(Some(loaded));
        self.app.settle();
    }

    fn shown(&self, selector: &str) -> bool {
        self.app.query(selector).is_some() && self.app.bounds(selector).width > 0.0
    }

    fn rows(&self) -> Vec<NodeHandle> {
        self.app.query_all(".slist-row")
    }

    fn class(&self, row: &NodeHandle) -> String {
        row.get_attribute("class").unwrap_or_default()
    }
}

#[test]
fn home_lists_its_posts_newest_first_with_the_reader_beside() {
    let mut win = Window::open();
    win.load(articles(3), false);
    let rows = win.rows();
    assert_eq!(rows.len(), 3);
    let texts: Vec<String> = rows.iter().map(|r| win.app.text(r.clone())).collect();
    assert!(texts[0].contains("Article 3"), "{texts:?}");
    assert!(texts[2].contains("Article 1"), "{texts:?}");
    // Home says where each is, and who wrote it before its line.
    assert!(texts[0].contains("Home group"), "{}", texts[0]);
    assert!(texts[0].contains("general"), "{}", texts[0]);
    assert!(texts[0].contains("What 3 says."), "{}", texts[0]);
    assert!(texts[0].contains("bob"), "{}", texts[0]);
    // The list at its width, and a word beside it until a post is chosen.
    assert!((win.app.bounds(".social-pane.listing").width - 320.0).abs() < 1.0);
    assert!(win.shown(".slist-none"));
    assert!(win.app.text(".slist-none").contains("Choose a post"));
    assert!(!win.shown(".spost-pane"));
    assert!(!win.shown(".sstream"), "no stream");
}

#[test]
fn unread_posts_have_a_dot_and_the_post_open_is_chosen() {
    let mut win = Window::open();
    win.load(articles(3), false);
    let rows = win.rows();
    let classes: Vec<String> = rows.iter().map(|r| win.class(r)).collect();
    assert!(classes[0].contains("unread") && classes[1].contains("unread"));
    assert!(!classes[2].contains("unread"), "Article 1 is read");
    assert!(classes.iter().all(|c| !c.contains("chosen")));
    let dot = win.app.query(".slist-row.unread .slist-dot").unwrap();
    assert!(win.app.bounds(dot).width > 0.0, "the dot shows");
    let read_dot = win.app.query_all(".slist-dot").pop().unwrap();
    assert_eq!(win.app.bounds(read_dot).width, 0.0, "a read post has none");

    // A click opens the post in the reader, beside the list.
    win.app.click_on(rows[1].clone());
    win.app.settle();
    let at = MessageAt::of(&article(2, HELP).item);
    assert_eq!(win.state.social.reader.open.get(), Some(at));
    assert!(win.class(&win.rows()[1]).contains("chosen"));
    assert!(!win.class(&win.rows()[0]).contains("chosen"));
    assert!(win.shown(".spost-pane"));
    assert!(!win.shown(".slist-none"));
    let list = win.app.bounds(".slist");
    assert!(win.app.bounds(".spost-pane").x >= list.x + list.width - 1.0);

    // Chosen follows the reader, wherever it is opened from.
    let other = MessageAt::of(&article(3, GENERAL).item);
    win.state.open_social_post(other);
    win.app.settle();
    assert!(win.class(&win.rows()[0]).contains("chosen"));
    assert!(!win.class(&win.rows()[1]).contains("chosen"));
    win.state.close_social_post();
    win.app.settle();
    assert!(win.rows().iter().all(|r| !win.class(r).contains("chosen")));
    assert!(win.shown(".slist-none"));

    // Marked read (by the reader), its dot goes, and its row stays.
    let mut marked = articles(3);
    marked[2].item.message.unread = false;
    win.rows()[0].set_attribute("data-kept", "yes");
    win.load(marked, false);
    assert!(!win.class(&win.rows()[0]).contains("unread"));
    let kept = win.rows()[0].get_attribute("data-kept");
    assert_eq!(kept.as_deref(), Some("yes"), "the same row");
}

#[test]
fn a_list_that_fails_to_load_says_so_and_tries_again() {
    let mut win = Window::open();
    let stream = win.state.social.stream;
    let first = stream.again.get();
    win.app.settle();
    assert_eq!(
        stream.again.get(),
        first,
        "nothing tries again while all is well"
    );
    // Its first failure is tried again once by itself. What does it is
    // the list's load mark: the failure's line goes in above it, and its
    // layout, told to the list (`load_mark` → `moved` →
    // `State::go_back_social`), tries again, as a stream's top does.
    stream.failed.set(true);
    win.app.settle();
    assert_eq!(stream.again.get(), first + 1);
    assert!(!stream.failed.get(), "tried again");
    // ...and when that fails too, it says so.
    stream.failed.set(true);
    win.app.settle();
    assert!(win.shown(".slist-failed"));
    assert!(
        win.app
            .text(".slist-failed")
            .contains("Couldn't load the posts.")
    );
    let again = win.state.social.stream.again.get();
    win.app.click_on(".slist-failed .social-btn");
    win.app.settle();
    assert!(!win.state.social.stream.failed.get());
    assert_eq!(win.state.social.stream.again.get(), again + 1);
    assert!(!win.shown(".slist-failed"));
}

#[test]
fn an_empty_list_says_so_and_none_says_nothing_while_it_loads() {
    let mut win = Window::open();
    assert!(win.shown(".slist"));
    assert!(!win.shown(".slist-empty"), "not loaded yet");
    win.load(Vec::new(), false);
    assert!(win.shown(".slist-empty"));
    let said = win.app.text(".slist-empty");
    assert!(
        said.contains("No posts from the channels you follow"),
        "{said}"
    );
}

#[test]
fn scrolled_near_its_end_the_list_shows_a_page_more() {
    let mut win = Window::open();
    win.load(articles(40), true);
    let stream = win.state.social.stream;
    assert_eq!(stream.limit.get(), PAGE, "the first page fills the list");
    assert!(!stream.reading_back.get());
    let list = win.app.query(".slist-scroll").unwrap();
    let left = list.scroll_height() - list.client_height();
    assert!(left > 300.0, "it scrolls");
    win.app.wheel_on(".slist-scroll", 0.0, 100.0);
    win.app.settle();
    assert!(stream.reading_back.get(), "what shows stays");
    assert_eq!(stream.limit.get(), PAGE);
    win.app.wheel_on(".slist-scroll", 0.0, left);
    win.app.settle();
    assert_eq!(stream.limit.get(), 2 * PAGE);
}

#[test]
fn a_list_too_short_to_scroll_shows_more_at_once() {
    let mut win = Window::open();
    win.load(articles(2), true);
    assert_eq!(win.state.social.stream.limit.get(), 2 * PAGE);
}

/// Article `n` with a cover picture, the picture loaded.
fn with_cover(win: &Window, n: i64) -> Shown {
    let mut shown = article(n, GENERAL);
    let id = format!("cover_{n}");
    shown.item.message.message["cover"] = json!(id);
    shown.item.message.message["attachments"] = json!([{
        "id": id, "mime": "image/png", "size": 2048, "filename": "cover.png",
        "url": format!("https://cdn.example/{n}/cover"),
    }]);
    shown.media = crate::social_media::media_of(&shown.item);
    let key = crate::social_pictures::pic_key(&shown.media[0], Shape::Pair);
    let src = rinch::image::register_rgba("list-cover", 2, 2, vec![255u8; 16]).unwrap();
    let ready = crate::social_pictures::Pic::Ready {
        src,
        small: false,
        width: 2,
        height: 2,
    };
    win.state.social.pictures.pics.update(|p| {
        p.insert(key, ready);
    });
    shown
}

#[test]
fn a_click_on_a_cover_opens_the_post_once() {
    let mut win = Window::open();
    let shown = with_cover(&win, 1);
    let at = MessageAt::of(&shown.item);
    win.load(vec![shown], false);
    assert!(win.shown(".slist-thumb .spic-open"), "the cover shows");
    let opened = Rc::new(Cell::new(0));
    let counted = opened.clone();
    let reader = win.state.social.reader;
    Effect::new(move || {
        if reader.open.get().is_some() {
            counted.set(counted.get() + 1);
        }
    });
    win.app.click_on(".slist-thumb .spic-open");
    win.app.settle();
    assert_eq!(reader.open.get(), Some(at));
    assert_eq!(
        opened.get(),
        1,
        "opened by the cover alone, not the row too"
    );
}
