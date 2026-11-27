//! The open view's stream, after the Social mockup: its messages oldest at
//! the top under day headings, a person's run of messages under one face,
//! the composer at the foot, and files dropped on it joining the
//! composer's tray. It opens at the newest; scrolled to its top, it shows
//! a page more.

use std::hash::{Hash, Hasher};

use postrinch_commands::SocialPlaceInfo;
use rinch::prelude::*;
use rinch::{Effect, ScrollEvent, untracked};

use crate::social_compose::Composer;
use crate::social_stream::Loaded;
use crate::social_stream_load::place_label;
use crate::social_stream_post::{post_choices, posts_to};
use crate::social_stream_shown::{Row, Shown, rows};
use crate::social_ui::place_ref;
use crate::state::State;
use crate::ui::social_composer::{Target, social_composer};
use crate::ui::social_message::{Context, social_message};

/// How near its top, in pixels, the stream is scrolled before it shows a
/// page more.
const NEAR_TOP: f64 = 120.0;

/// The stream of the open view, when it is loaded.
pub fn shown_stream(state: State) -> Memo<Option<Loaded>> {
    Memo::new(move || {
        let open = state.social.open.get();
        state.social.stream.loaded.get().filter(|l| l.view == open)
    })
}

#[component]
pub fn social_stream(state: State, composer: Composer) -> NodeHandle {
    let loaded = shown_stream(state);
    let places = Memo::new(move || loaded.with(|l| l.as_ref().map(|l| l.places.clone()).unwrap_or_default()));
    let tab = Memo::new(move || loaded.with(|l| l.as_ref().and_then(|l| l.tab.clone())));
    let to = Memo::new(move || {
        let chosen = state.social.stream.posting_to.get();
        places.with(|p| posts_to(p, tab.get().as_ref(), chosen.as_ref()).cloned())
    });
    let target = Memo::new(move || {
        to.get().map(|p| Target {
            place: place_ref(&p),
            reply_to: None,
            placeholder: format!("Message {}", place_label(&p)),
        })
    });
    let choices = Memo::new(move || places.with(|p| post_choices(p, tab.get().as_ref())));
    let rows = Memo::new(move || {
        loaded.with(|l| l.as_ref().map(|l| rows(&l.messages, &crate::dates::now())).unwrap_or_default())
    });
    let end = rsx! { div { class: "sstream-end" } };
    let scroller = rsx! {
        div { class: "sstream-scroll",
            onscroll: move |e: ScrollEvent| {
                if e.scroll_top < NEAR_TOP {
                    state.show_older_social();
                }
            },
            for row in rows.get() {
                div { key: row.key(), {row_node(__scope, state, row.clone(), composer, places)} }
            }
            {end.clone()}
        }
    };
    keep_place(loaded, scroller.clone(), end);
    rsx! {
        div { class: "sstream",
            onfiledragenter: move || composer.dragging.set(to.with(Option::is_some)),
            onfiledragleave: move || composer.dragging.set(false),
            ondropfiles: move |dropped: Vec<rinch::file::LocalFile>| {
                composer.dragging.set(false);
                if to.with(Option::is_some) {
                    composer.attach(dropped);
                }
            },
            {scroller}
            div { class: "sdrop",
                style: {move || if composer.dragging.get() { "" } else { "display: none" }},
                div { class: "sdrop-card",
                    div { class: "sdrop-arrow", "\u{21e9}" }
                    b { {move || to.get().map(|p| format!("Drop to attach to {}", place_label(&p))).unwrap_or_default()} }
                    if state.social.stream.thread.get().is_some() {
                        span { class: "sdrop-hint", "Drop on the thread to attach to a reply instead." }
                    }
                }
            }
            if to.with(Option::is_some) {
                {social_composer(__scope, state, composer, target, choices)}
            }
        }
    }
}

/// One row: a day's heading, or a message.
#[component]
fn row_node(state: State, row: Row, composer: Composer, places: Memo<Vec<SocialPlaceInfo>>) -> NodeHandle {
    match row {
        Row::Day(day) => rsx! { div { class: "sday", {day} } },
        Row::Message { shown, cont } => {
            let context = Context {
                may_react: untracked(|| places.with(|p| may_react(p, &shown))),
                in_thread: false,
            };
            let id = anchor(&shown);
            rsx! {
                div { id: id,
                    {social_message(__scope, state, shown.clone(), cont, None, composer, context)}
                }
            }
        }
    }
}

/// Keep the stream where the person is reading: at the newest when it
/// opens or a message arrives, and on the message that was oldest when a
/// page more is shown above it.
fn keep_place(loaded: Memo<Option<Loaded>>, scroller: NodeHandle, end: NodeHandle) {
    let mut last: Option<(String, String)> = None;
    Effect::new(move || {
        let ends = loaded.with(|l| {
            let l = l.as_ref()?;
            Some((anchor(l.messages.first()?), anchor(l.messages.last()?)))
        });
        match (&last, &ends) {
            // A page more above the same newest message: back to where the
            // oldest was.
            (Some((oldest, newest)), Some((now_oldest, now_newest)))
                if newest == now_newest && oldest != now_oldest =>
            {
                if let Some(was) = scroller.query_selector(&format!("#{oldest}")) {
                    was.scroll_into_view();
                }
            }
            (Some((_, newest)), Some((_, now_newest))) if newest == now_newest => {}
            (_, Some(_)) => end.scroll_into_view(),
            (_, None) => {}
        }
        last = ends;
    });
}

/// Whether `shown`'s place takes reactions.
pub fn may_react(places: &[SocialPlaceInfo], shown: &Shown) -> bool {
    let m = shown.message();
    places
        .iter()
        .find(|p| p.place.id == m.place && p.place.account.eq_ignore_ascii_case(&m.account))
        .is_some_and(|p| p.may_react)
}

/// An element id for a message, the same however it changes.
fn anchor(shown: &Shown) -> String {
    let m = shown.message();
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (&m.account, &m.place, &m.id).hash(&mut h);
    format!("smsg-{:x}", h.finish())
}

pub const CSS: &str = r#"
.sstream { position: relative; flex: 1; min-height: 0; display: flex; flex-direction: column; }
.sstream-scroll { flex: 1; min-height: 0; overflow-y: auto; padding: 10px 14px; }
.sstream-end { height: 1px; }
.sday { display: flex; align-items: center; gap: 10px; font-size: 12px; color: var(--faint); margin: 10px 0 6px; }
.sday::before, .sday::after { content: ""; flex: 1; height: 1px; background: var(--line-soft); }
.sdrop { position: absolute; left: 0; top: 0; right: 0; bottom: 0; margin: 6px; background: var(--accent-tint); border: 2px dashed var(--accent); border-radius: 8px; display: flex; align-items: center; justify-content: center; z-index: 5; }
.sdrop-card { background: var(--surface); border-radius: 12px; padding: 22px 30px; display: flex; flex-direction: column; align-items: center; gap: 4px; box-shadow: 0 12px 32px rgba(0,0,0,.18); color: var(--accent-ink); }
.sdrop-arrow { font-size: 30px; }
.sdrop-hint { font-size: 12px; opacity: .8; }
"#;
