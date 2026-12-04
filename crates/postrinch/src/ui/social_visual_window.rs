//! The window in Social mode, off screen, over the demo store
//! (`postrinch-demo`): the modes rail and Social beside it, in the window's
//! fonts, theme and style sheets, loaded by the window's own loader. For the
//! visual tests (social_visual_tests.rs), which look at what is laid out
//! and drawn, as a person would see it.
//!
//! The style sheets are the ones `ui::app` puts in the window. `ui::app`
//! itself also starts sync, the tray and the update check, which a test must
//! not, so it is not mounted: a sheet added there is added here too.

use std::time::{Duration, Instant};

use postrinch_commands::Commands;
use postrinch_store::Store;
use rinch::prelude::*;
use rinch::testing::TestApp;

use crate::state::{State, View};
use crate::ui::*;

/// How long the loader may take to answer, on a slow CI runner.
const LOADED_WITHIN: Duration = Duration::from_secs(30);

/// The window's size, the demo's screenshots' size.
pub const WIDTH: u32 = 1400;
pub const HEIGHT: u32 = 860;

/// The window in Social mode over the demo store.
pub struct Window {
    pub app: TestApp,
    pub state: State,
    pub store: Store,
    _dir: tempfile::TempDir,
}

impl Window {
    /// The demo store seeded, the window open on Social's Home, and
    /// everything Home shows loaded.
    pub fn demo() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("postrinch");
        postrinch_demo::seed(&root, &jiff::Zoned::now()).expect("the demo store");
        let store = Store::open(&root).unwrap();
        let commands = Commands::new(store.clone());
        crate::actions::init(std::rc::Rc::new(commands.clone()), None);
        let state = State::with(crate::appearance::Settings::default());
        state.view.set(View::Social);
        let loading = commands.clone();
        let app = TestApp::builder(move |__scope| {
            state.load(&loading);
            body(__scope, state)
        })
        .size(WIDTH, HEIGHT)
        .fonts(crate::fonts::FONTS)
        .theme(crate::fonts::theme())
        .mount();
        let mut window = Self {
            app,
            state,
            store,
            _dir: dir,
        };
        window.until("the views", |w| {
            w.app.query_all(".social-sidebar .view-row").len() > 6
        });
        window.until("Home's posts", |w| w.app.query_all(".slist-row").len() > 1);
        window
    }

    /// Open the view named `name` from the sidebar, and wait until it shows
    /// more than one of `rows`.
    pub fn open(&mut self, name: &str, rows: &str) {
        let row = self
            .app
            .query_all(".social-sidebar .view-row .row-open")
            .into_iter()
            .find(|r| self.app.text(r).contains(name))
            .unwrap_or_else(|| panic!("no view {name} in the sidebar"));
        self.app.click_on(&row);
        let rows = rows.to_owned();
        self.until(name, move |w| {
            let chosen = w.app.query(".social-sidebar .view-row.chosen");
            chosen.is_some_and(|c| w.app.text(&c).contains(name))
                && w.app.query_all(&rows).len() > 1
        });
    }

    /// Run the window's turns until `done`, as the loader answers on
    /// threads of its own; `what` names it if it never comes.
    pub fn until(&mut self, what: &str, done: impl Fn(&Self) -> bool) {
        let started = Instant::now();
        loop {
            self.app.settle();
            if done(self) {
                return;
            }
            assert!(
                started.elapsed() < LOADED_WITHIN,
                "{what} did not load within {LOADED_WITHIN:?}"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

/// The window's body in Social mode, under the window's style sheets: the
/// part of `ui::app` below its title bar.
#[component]
fn body(state: State) -> NodeHandle {
    rsx! {
        div { class: "app", style: "height: 100%;",
            style { {palette::LIGHT} }
            style { {style::CSS} }
            style { {postrinch_render::HOST_CSS} }
            style { {rail::CSS} {status_line::CSS} {panel::CSS} {chooser::CSS} }
            style { {social::CSS} {social_sidebar::CSS} {social_head::CSS} {social_panel_places::CSS} {social_controls::CSS} }
            style { {social_messages::CSS} {social_new_message::CSS} {social_person::CSS} {social_stream::CSS} {social_message::CSS} {social_media::CSS} {social_video::CSS} {social_lightbox::CSS} {social_thread::CSS} {social_composer::CSS} {social_tray::CSS} {social_delete::CSS} }
            style { {social_list::CSS} {social_post_card::CSS} {social_reader::CSS} {social_reader_post::CSS} }
            style { {social_directory::CSS} {social_ask::CSS} {social_join::CSS} {social_invites::CSS} {social_leave::CSS} }
            style { {social_add::CSS} {social_account::CSS} {social_profile::CSS} }
            style { {social_writer::CSS} {social_drafts::CSS} {social_discard_ask::CSS} {social_writer_bar::CSS} {social_writer_article::CSS} {social_writer_memo::CSS} {social_writer_preview::CSS} }
            {social_lightbox::social_lightbox(__scope, state)}
            div { class: "window-body",
                {rail::rail(__scope, state)}
                {social::social(__scope, state)}
            }
        }
    }
}
