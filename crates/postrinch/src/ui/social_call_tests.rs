//! A call channel open in Social, laid out in a window of its own, off
//! screen.

use postrinch_commands::SocialPlaceInfo;
use postrinch_store::ReadAs;
use rinch::testing::TestApp;
use serde_json::{Value, json};

use super::*;
use crate::social_test_world::{GENERAL, World, world};
use crate::social_ui::place_ref;
use crate::state::View;
use crate::ui::{social, social_head, social_list, social_stream};

struct Window {
    _w: World,
    view: String,
    /// Whether the view holds general alone: a list has no tabs, so it
    /// shows a place on its own only when that is its only place.
    alone: bool,
    state: State,
    app: TestApp,
}

impl Window {
    /// Social open on a view of both channels, with general made a call channel whose `call`
    /// is `call`, and its tab chosen.
    fn open(call: Value) -> Self {
        Self::open_as(call, ReadAs::Stream)
    }

    /// The same, the view read as `read_as`; read as a list, the view holds
    /// general alone.
    fn open_as(call: Value, read_as: ReadAs) -> Self {
        let w = world();
        let state = State::with(crate::appearance::Settings::default());
        let alone = read_as == ReadAs::List;
        let view = w.view();
        let mut views = w.commands.social_views().unwrap();
        for entry in &mut views {
            if entry.view.id == view {
                entry.view.read_as = read_as;
                if alone {
                    entry.view.places.retain(|p| p.id == GENERAL);
                }
            }
        }
        state.social.views.set(views);
        state.social.open.set(view.clone());
        state.view.set(View::Social);
        let app = TestApp::builder(move |__scope| {
            rsx! {
                div { style: "display: flex; height: 600px;",
                    style { {crate::ui::panel::CSS} {social::CSS} {social_head::CSS} {social_stream::CSS} {social_list::CSS} {CSS} }
                    style { ".panes { flex: 1; display: flex; min-width: 0; } .sidebar { width: 200px; flex: none; }" }
                    {social::social(__scope, state)}
                }
            }
        })
        .size(1200, 600)
        .mount();
        let mut win = Self {
            _w: w,
            view,
            alone,
            state,
            app,
        };
        win.set_call(call);
        let general = place_ref(&win.general());
        win.state.choose_social_tab(Some(general));
        win.app.settle();
        win
    }

    fn general(&self) -> SocialPlaceInfo {
        let places = self.state.social.places.get().1;
        places.into_iter().find(|p| p.place.id == GENERAL).unwrap()
    }

    /// The channel's record as the provider now tells it: a call channel
    /// with `call`.
    fn set_call(&mut self, call: Value) {
        let mut places = self._w.commands.social_view_places(&self.view).unwrap();
        if self.alone {
            places.retain(|p| p.place.id == GENERAL);
        }
        for p in &mut places {
            if p.place.id == GENERAL {
                p.place.object["type"] = json!("call");
                p.place.object["call"] = call.clone();
            }
        }
        self.state.social.places.set((self.view.clone(), places));
        self.app.settle();
    }

    fn shown(&self, selector: &str) -> bool {
        self.app.query(selector).is_some() && self.app.bounds(selector).width > 0.0
    }

    fn tab_call(&self) -> String {
        self.app
            .query_all(".social-tab-call")
            .into_iter()
            .find(|n| self.app.bounds(n.clone()).width > 0.0)
            .map(|n| self.app.text(n))
            .unwrap_or_default()
    }
}

/// `user` as a call summary lists a participant (§9.6).
fn person(user: &str) -> Value {
    json!({"user": user, "muted": false, "deafened": false, "camera": false, "screen": false})
}

#[test]
fn a_quiet_call_channel_says_nobody_is_in_a_call() {
    let win = Window::open(json!({"state": "inactive"}));
    assert!(win.shown(".scall"));
    assert!(!win.shown(".sstream"), "no stream in a call channel");
    let said = win.app.text(".scall");
    assert!(
        said.contains("No call in \u{2068}general\u{2069} right now"),
        "{said}"
    );
    assert!(said.contains("Postrinch can't join calls yet."), "{said}");
    assert!(!win.shown(".scall-live"));
    assert_eq!(win.tab_call(), "", "its tab counts nobody");
}

#[test]
fn a_call_on_shows_who_is_in_it_and_follows_the_record() {
    let mut win = Window::open(json!({
        "state": "active",
        "id": "call_1",
        "participants": [person("mira@b.example"), person("tomas@c.example")],
        "startedBy": "mira@b.example",
    }));
    assert!(win.shown(".scall-live"));
    assert_eq!(win.app.text(".scall-live"), "In a call");
    let people: Vec<String> = (win.app.query_all(".scall-person").into_iter())
        .map(|n| win.app.text(n))
        .collect();
    assert_eq!(people.len(), 2, "{people:?}");
    assert!(
        people[0].contains("mira") && people[0].contains("@mira@b.example"),
        "{people:?}"
    );
    assert!(people[1].contains("tomas"), "{people:?}");
    let started: Vec<bool> = (win.app.query_all(".scall-started").into_iter())
        .map(|n| win.app.bounds(n).width > 0.0)
        .collect();
    assert_eq!(started, [true, false], "who started it says so");
    assert!(
        win.app
            .text(".scall")
            .contains("Postrinch can't join calls yet.")
    );
    assert_eq!(win.tab_call(), "\u{25cf} 2");

    // Someone joins: the record says so, and the window follows.
    win.set_call(json!({
        "state": "active",
        "id": "call_1",
        "participants": [person("mira@b.example"), person("tomas@c.example"), person("ada@a.example")],
        "startedAt": "2026-12-04T09:58:00Z",
    }));
    assert_eq!(win.app.query_all(".scall-person").len(), 3);
    assert!(
        win.app
            .text(".scall-live")
            .starts_with("In a call \u{b7} since ")
    );
    assert_eq!(win.tab_call(), "\u{25cf} 3");

    // Mira leaves, and the record says Tomas started it.
    win.set_call(json!({
        "state": "active",
        "id": "call_1",
        "participants": [person("tomas@c.example"), person("ada@a.example")],
        "startedBy": "tomas@c.example",
    }));
    let people: Vec<String> = (win.app.query_all(".scall-person").into_iter())
        .map(|n| win.app.text(n))
        .collect();
    assert_eq!(people.len(), 2, "{people:?}");
    assert!(people.iter().all(|p| !p.contains("mira")), "{people:?}");
    let started: Vec<bool> = (win.app.query_all(".scall-started").into_iter())
        .map(|n| win.app.bounds(n).width > 0.0)
        .collect();
    assert_eq!(started, [true, false], "Tomas started it");
    assert_eq!(win.tab_call(), "\u{25cf} 2");

    // The call ends.
    win.set_call(json!({"state": "inactive"}));
    assert!(!win.shown(".scall-live"));
    assert!(
        win.app
            .text(".scall")
            .contains("No call in \u{2068}general\u{2069} right now")
    );
    assert_eq!(win.tab_call(), "");
}

#[test]
fn a_view_read_as_a_list_shows_a_call_channel_whole() {
    let win = Window::open_as(json!({"state": "inactive"}), ReadAs::List);
    assert!(win.shown(".scall"));
    assert!(!win.shown(".slist"), "no list");
    assert!(!win.shown(".slist-none"), "nothing to choose beside it");
    let pane = win.app.bounds(".social-pane");
    assert!(
        pane.width > 600.0,
        "the window's width, not the list's: {}",
        pane.width
    );
}
