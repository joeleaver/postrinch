//! The open view's stream, after the Social mockup: its messages oldest at
//! the top under day headings, a person's run of messages under one face,
//! the composer at the foot, and files dropped on it joining the
//! composer's tray. It opens at the newest; scrolled to its top, it shows
//! a page more.

use std::cell::RefCell;
use std::hash::{Hash, Hasher};

use postrinch_commands::SocialPlaceInfo;
use rinch::prelude::*;
use rinch::{Effect, untracked};

use crate::social_compose::{Composer, WriteTo};
use crate::social_stream::{Loaded, MessageAt};
use crate::social_stream_load::place_label;
use crate::social_stream_post::{post_choices, posts_to};
use crate::social_stream_shown::{Row, Shown, lasting, rows};
use crate::social_ui::{is_place, place_ref};
use crate::state::State;
use crate::ui::social_composer::{Target, Targets, social_composer};
use crate::ui::social_message::{Context, social_message};
use crate::ui::social_scroll::{Ends, Moved, Scrolled, moved};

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
    let places = Memo::new(move || loaded.get().map(|l| l.places).unwrap_or_default());
    let tab = Memo::new(move || loaded.get().and_then(|l| l.tab));
    let default = Memo::new(move || {
        let l = loaded.get()?;
        let chosen = state
            .social
            .stream
            .posting_to
            .with(|to| to.get(&written_for(&l)).cloned());
        posts_to(&l.places, l.tab.as_ref(), chosen.as_ref()).map(target_of)
    });
    let targets = Targets::new(composer, default, move |to| {
        let name = places
            .get()
            .iter()
            .find(|p| is_place(p, &to.place))
            .map(place_label);
        named(
            to.clone(),
            name.unwrap_or_else(|| "a place not in this view".into()),
        )
    });
    let Targets {
        target, mounted, ..
    } = targets;
    let choices = Memo::new(move || post_choices(&places.get(), tab.get().as_ref()));
    let rows = Memo::new(move || {
        loaded
            .get()
            .map(|l| rows(&l.messages, &crate::dates::now()))
            .unwrap_or_default()
    });
    Effect::new(move || {
        if let Some(l) = loaded.get() {
            let to = default.get().map(|t| t.to);
            untracked(|| composer.writes(&written_for(&l), to));
        }
    });
    let end = rsx! { div { class: "sstream-end" } };
    let scrolled = Scrolled::new(end.clone());
    let on_scroll = scrolled.clone();
    let scroller = rsx! {
        div { class: "sstream-scroll",
            onscroll: move |e: ScrollEvent| {
                on_scroll.moved();
                if e.scroll_top < NEAR_TOP {
                    state.show_older_social();
                }
            },
            for row in rows.get() {
                div { key: row_key(row, &places.get()), {row_node(__scope, state, row.clone(), composer, places)} }
            }
            {end}
        }
    };
    scrolled.list_is(&scroller);
    keep_place(loaded, scrolled);
    rsx! {
        div { class: "sstream",
            onfiledragenter: move || composer.dragging.set(mounted.get()),
            onfiledragleave: move || composer.dragging.set(false),
            ondropfiles: move |dropped: Vec<rinch::file::LocalFile>| {
                composer.dragging.set(false);
                if mounted.get() {
                    composer.attach(dropped);
                }
            },
            {scroller}
            div { class: "sdrop",
                style: {move || if composer.dragging.get() { "" } else { "display: none" }},
                div { class: "sdrop-card",
                    div { class: "sdrop-arrow", "\u{21e9}" }
                    b { {move || drop_line(composer, target)} }
                    if state.social.stream.thread.get().is_some() {
                        span { class: "sdrop-hint", "Drop on the thread to attach to a reply instead." }
                    }
                }
            }
            if mounted.get() {
                {social_composer(__scope, state, composer, target, choices)}
            }
        }
    }
}

/// One row: a day's heading, or a message.
#[component]
fn row_node(
    state: State,
    row: Row,
    composer: Composer,
    places: Memo<Vec<SocialPlaceInfo>>,
) -> NodeHandle {
    match row {
        Row::Day(day) => rsx! { div { class: "sday", {day} } },
        Row::Message { shown, cont } => {
            let context = Context {
                may_react: untracked(|| may_react(&places.get(), &shown)),
                in_thread: false,
            };
            let id = anchor(&lasting(&shown.item));
            rsx! {
                div { id: id,
                    {social_message(__scope, state, (*shown).clone(), cont, None, composer, context)}
                }
            }
        }
    }
}

/// Keep the stream scrolled to what it should show (social_scroll.rs).
fn keep_place(loaded: Memo<Option<Loaded>>, scrolled: Scrolled) {
    let last: RefCell<Option<Ends>> = RefCell::new(None);
    Effect::new(move || {
        let Some(l) = loaded.get() else { return };
        let (Some(first), Some(newest)) = (l.messages.first(), l.messages.last()) else {
            return;
        };
        let now = Ends {
            of: written_for(&l),
            oldest: lasting(&first.item),
            newest: lasting(&newest.item),
        };
        let last = last.replace(Some(now.clone()));
        match moved(last.as_ref(), &now) {
            Moved::Opened => scrolled.to_end(),
            Moved::Arrived => scrolled.arrived(newest),
            Moved::Older => {
                if let Some(last) = last {
                    scrolled.keep_at_top(&anchor(&last.oldest));
                }
            }
            Moved::Same => scrolled.stay(),
        }
    });
}

/// A place the composer posts to.
fn target_of(p: &SocialPlaceInfo) -> Target {
    let to = WriteTo {
        place: place_ref(p),
        reply_to: None,
    };
    named(to, place_label(p))
}

fn named(to: WriteTo, label: String) -> Target {
    Target {
        to,
        placeholder: format!("Message {label}"),
        label,
    }
}

/// What the card shown while files are dragged over says.
fn drop_line(composer: Composer, target: Memo<Option<Target>>) -> String {
    if composer.editing.get().is_some() {
        return "Drop to attach to the message you are editing".into();
    }
    target
        .get()
        .map(|t| format!("Drop to attach to {}", t.label))
        .unwrap_or_default()
}

/// Changes whenever what a row shows or offers does.
fn row_key(row: &Row, places: &[SocialPlaceInfo]) -> String {
    match row {
        Row::Day(_) => row.key(),
        Row::Message { shown, .. } => format!("{}|{}", row.key(), may_react(places, shown)),
    }
}

/// What the stream is of, which its composer writes for: a view's tab.
fn written_for(l: &Loaded) -> String {
    match &l.tab {
        Some(tab) => format!("{}|{}|{}", l.view, tab.account, tab.id),
        None => l.view.clone(),
    }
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
fn anchor(at: &MessageAt) -> String {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    at.hash(&mut h);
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
