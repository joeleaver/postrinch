//! The open view's stream, after the Social mockup: its messages oldest at
//! the top under day headings, a person's run of messages under one face,
//! the composer at the foot, and files dropped on it joining the
//! composer's tray. It opens at the newest; scrolled near its top, or too
//! short to scroll, it shows a page more, from the store and then from its
//! places' providers, with a line at its top while one is asked or could
//! not be.

use std::cell::{Cell, RefCell};
use std::hash::{Hash, Hasher};

use postrinch_commands::{MESSAGES, SocialPlaceInfo};
use postrinch_store::{PlaceKind, SocialReplies};
use rinch::prelude::*;
use rinch::{Effect, untracked};

use crate::social_compose::{Composer, WriteTo};
use crate::social_stream::{Loaded, MessageAt};
use crate::social_stream_older::Line;
use crate::social_stream_post::{post_choices, posts_to};
use crate::social_stream_shown::{Row, Shown, lasting, read_aside, rows};
use crate::social_ui::{is_place, place_ref};
use crate::state::State;
use crate::ui::social_composer::{Target, Targets, social_composer};
use crate::ui::social_composer_reply::Replying;
use crate::ui::social_message::{Context, social_message};
use crate::ui::social_messages;
use crate::ui::social_quote::quoted_name;
use crate::ui::social_scroll::{Go, Scrolled, Seen, stream_goes};
use crate::ui::social_stream_back::{marked, social_stream_back};

/// How near its top, in pixels, the stream is scrolled before it shows a
/// page more.
const NEAR_TOP: f64 = 120.0;

/// The stream of the open view, when it is loaded.
pub fn shown_stream(state: State) -> Memo<Option<Loaded>> {
    Memo::new(move || {
        let open = state.social.open.get();
        let loaded = state
            .social
            .stream
            .loaded
            .get()
            // A list's posts are the list's (ui/social_list.rs).
            .filter(|l| l.view == open && !l.list)?;
        // In Messages only the conversation the head names, so that what is
        // written goes to the person it names.
        let shown = state.social.open_tab();
        let other = shown.is_none() || loaded.tab != shown;
        (open != MESSAGES || !other).then_some(loaded)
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
        posts_to(&l.places, l.tab.as_ref(), chosen.as_ref()).map(|p| target_of(state, p))
    });
    let targets = Targets::new(composer, default, move |to| {
        let name = places
            .get()
            .iter()
            .find(|p| is_place(p, &to.place))
            .map(|p| state.social_place_label(p));
        let mut target = named(
            to.clone(),
            name.unwrap_or_else(|| "a place not in this view".into()),
        );
        target.replying = loaded
            .get()
            .and_then(|l| replying(state, &l, &places.get(), to));
        target
    });
    let target = targets.target;
    let off = Memo::new(move || {
        let to = tab.get()?;
        state.message_off(&to.account).map(|_| to)
    });
    let mounted = Memo::new(move || targets.mounted.get() && off.get().is_none());
    let choices = Memo::new(move || post_choices(&places.get(), tab.get().as_ref()));
    // Replies at their own time, each quoting what it answers.
    let inline = Memo::new(move || {
        loaded
            .get()
            .is_some_and(|l| l.replies == SocialReplies::Stream)
    });
    // Nothing in a row says whether it is read, so its data leaves that
    // out: the keyed list below draws a row again when its data changes,
    // which would lose a menu open on it as it is marked read.
    let rows = Memo::new(move || {
        loaded
            .get()
            .map(|l| rows(&read_aside_all(l.messages), &crate::dates::now()))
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
    let marks = scrolled.marks();
    let loads = Memo::new(move || vec![marks.get()]);
    let row_list = rsx! {
        div { class: "sstream-rows",
            for row in rows.get() {
                let id = row_id(&row);
                let mark = id.clone();
                div { key: row_key(row, &places.get(), inline.get()), id: id,
                    class: {move || if marked(state, &mark) { "sstream-row marked" } else { "sstream-row" }},
                    {row_node(__scope, state, row.clone(), composer, places, inline.get())}
                }
            }
        }
    };
    let on_laid_out = scrolled.clone();
    let scroller = rsx! {
        div { class: "sstream-scroll",
            onscroll: move |_: ScrollEvent| {
                on_scroll.moved();
                state.social.pictures.look_soon();
                reads_back(state, loaded, &on_scroll);
                state.go_back_social(on_scroll.top() < NEAR_TOP);
                // Back at the newest, and away from the message a quote went
                // to, the jump is over. Not on the way there, nor when that
                // message is among the newest.
                if on_scroll.at_end() && left_quote(state, &on_scroll) {
                    state.social.stream.jump.set(None);
                }
            },
            {older_line(__scope, state, loaded)}
            {row_list.clone()}
            for n in loads.get() {
                div { key: n, {load_mark(__scope, state, on_laid_out.clone())} }
            }
            {end}
        }
    };
    scrolled.list_is(&scroller);
    scrolled.hold(&row_list);
    let back = social_stream_back(__scope, state, loaded, scrolled.clone());
    keep_place(state, loaded, scrolled);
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
            // Back floats over the stream's foot, above the composer.
            div { class: "sstream-view",
                {scroller}
                {back}
            }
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
            for to in off.get() {
                div { key: to.id.clone(), {social_messages::composer_off(__scope, state, to.clone())} }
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
    inline: bool,
) -> NodeHandle {
    match row {
        Row::Day { label, .. } => rsx! { div { class: "sday", {label} } },
        Row::Message { shown, cont } => {
            let context = Context {
                may_react: untracked(|| may_react(&places.get(), &shown)),
                may_moderate: untracked(|| may_moderate(&places.get(), &shown)),
                private: untracked(|| is_private(&places.get(), &shown)),
                in_thread: false,
                may_edit: true,
                inline,
            };
            social_message(
                __scope,
                state,
                (*shown).clone(),
                cont,
                None,
                composer,
                context,
            )
        }
    }
}

/// The line at the stream's top about older messages. Its room is there
/// for as long as there may be some, so that it comes and goes without
/// moving anything.
#[component]
fn older_line(state: State, loaded: Memo<Option<Loaded>>) -> NodeHandle {
    let may_ask = Memo::new(move || loaded.get().is_some_and(|l| l.ask.is_some() && !l.older));
    let line = Memo::new(move || state.social.stream.older.with(|o| o.line()));
    // A filtered view goes further back only when asked to.
    let further = Memo::new(move || {
        loaded
            .get()
            .is_some_and(|l| state.social.stream.older.with(|o| o.further(&l)).is_some())
    });
    rsx! {
        div { class: "sstream-older",
            style: {move || if line.get().is_some() || may_ask.get() { "" } else { "display: none" }},
            span { {move || line.get().map(Line::text).unwrap_or_default()} }
            if line.get() == Some(Line::Failed { retry: true }) {
                button { class: "social-btn", onclick: move || state.retry_older_social(), "Try again" }
            }
            if further.get() {
                button { class: "social-btn", onclick: move || state.look_further_social(), "Look further back" }
            }
        }
    }
}

/// A mark made anew for each load of the stream, and for a row to show
/// ([`Scrolled::show`]), so that its first layout is told even when nothing
/// in it moved: then the stream is put where it belongs, and goes further
/// back if what it shows is too little.
#[component]
fn load_mark(state: State, scrolled: Scrolled) -> NodeHandle {
    let mark = rsx! { div { class: "sstream-mark" } };
    let bounds = mark.bounds_signal();
    let told = Cell::new(false);
    Effect::new(move || {
        let laid_out = bounds.with(|b| b.width > 0.0);
        if laid_out && !told.replace(true) {
            untracked(|| {
                scrolled.settle();
                state.go_back_social(scrolled.top() < NEAR_TOP);
            });
        }
    });
    mark
}

/// Whether the stream went to a followed quote's message, and it is no
/// longer in sight.
fn left_quote(state: State, scrolled: &Scrolled) -> bool {
    let at = state
        .social
        .stream
        .jump
        .with(|j| j.as_ref().and_then(|j| j.at.clone()));
    at.is_some_and(|at| !scrolled.sees(&anchor(&at)))
}

/// Keep the stream scrolled to what it should show (social_scroll.rs), with
/// a fresh mark for each load.
fn keep_place(state: State, loaded: Memo<Option<Loaded>>, scrolled: Scrolled) {
    let last: RefCell<Option<Seen>> = RefCell::new(None);
    Effect::new(move || {
        let Some(l) = loaded.get() else { return };
        untracked(|| scrolled.mark_anew());
        let now = seen(&l);
        let before = last.take();
        let goes = now
            .as_ref()
            .zip(l.messages.last())
            .map(|(now, newest)| stream_goes(before.as_ref(), now, newest));
        *last.borrow_mut() = now.map(|now| now.after(before));
        match goes {
            Some(Go::End) => scrolled.to_end(),
            Some(Go::Stay) => scrolled.stay(),
            Some(Go::Hold) => {}
            None => return,
        }
        untracked(|| reads_back(state, loaded, &scrolled));
    });
}

/// Note whether the person reads back in the stream. What was open before
/// stays up until what is open now is loaded, and says nothing of it.
fn reads_back(state: State, loaded: Memo<Option<Loaded>>, scrolled: &Scrolled) {
    if loaded.get().is_some_and(|l| state.is_open_social(&l)) {
        let back = !scrolled.at_end();
        state.social.stream.reading_back.set(back);
    }
}

/// What a stream is of, and its messages; `None` when it shows none. Opened
/// again it is another, so that it goes to its newest.
fn seen(l: &Loaded) -> Option<Seen> {
    let of = format!("{}|{}", l.at.showing(), written_for(l));
    Seen::of(of, &l.messages)
}

/// A place the composer posts to.
fn target_of(state: State, p: &SocialPlaceInfo) -> Target {
    let to = WriteTo {
        place: place_ref(p),
        reply_to: None,
    };
    named(to, state.social_place_label(p))
}

fn named(to: WriteTo, label: String) -> Target {
    Target {
        to,
        placeholder: format!("Message {label}"),
        label,
        answering: None,
        replying: None,
    }
}

/// The message `to` answers, as "Replying to" over the composer names
/// it, when the stream shows it.
fn replying(
    state: State,
    l: &Loaded,
    places: &[SocialPlaceInfo],
    to: &WriteTo,
) -> Option<Replying> {
    let id = to.reply_to.as_ref()?;
    let shown = l.messages.iter().find(|s| {
        let m = s.message();
        (m.id == *id || lasting(&s.item).id == *id)
            && m.place == to.place.id
            && m.account.eq_ignore_ascii_case(&to.place.account)
    });
    let Some(shown) = shown else {
        return Some(Replying {
            author: String::new(),
            text: "a message".into(),
        });
    };
    let m = shown.message();
    let private = is_private(places, shown);
    let text = if m.deleted {
        "Deleted".into()
    } else {
        crate::social_post_row::plain(&shown.html)
    };
    Some(Replying {
        author: quoted_name(state, &m.account, &m.author, private),
        text,
    })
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

/// `shown`, each without whether it is read ([`read_aside`]).
fn read_aside_all(shown: Vec<Shown>) -> Vec<Shown> {
    shown
        .into_iter()
        .map(|mut s| {
            s.item = read_aside(s.item);
            s
        })
        .collect()
}

/// Changes whenever what a row shows or offers does.
fn row_key(row: &Row, places: &[SocialPlaceInfo], inline: bool) -> String {
    match row {
        Row::Day { .. } => row.key(),
        Row::Message { shown, .. } => format!(
            "{}|{}|{}|{inline}",
            row.key(),
            may_react(places, shown),
            may_moderate(places, shown)
        ),
    }
}

/// What the stream is of, which its composer writes for: a view's tab.
fn written_for(l: &Loaded) -> String {
    crate::social_compose_held::tab_key(&l.view, l.tab.as_ref())
}

/// Whether `shown`'s place takes reactions.
pub fn may_react(places: &[SocialPlaceInfo], shown: &Shown) -> bool {
    place_of(places, shown).is_some_and(|p| p.may_react)
}

/// Whether the person may delete others' messages in `shown`'s place.
fn may_moderate(places: &[SocialPlaceInfo], shown: &Shown) -> bool {
    place_of(places, shown).is_some_and(|p| p.may_moderate)
}

/// Whether `shown` is in a private conversation.
fn is_private(places: &[SocialPlaceInfo], shown: &Shown) -> bool {
    place_of(places, shown).is_some_and(|p| p.place.kind == PlaceKind::Conversation)
}

fn place_of<'a>(places: &'a [SocialPlaceInfo], shown: &Shown) -> Option<&'a SocialPlaceInfo> {
    let m = shown.message();
    places
        .iter()
        .find(|p| p.place.id == m.place && p.place.account.eq_ignore_ascii_case(&m.account))
}

/// A message's row's element id; a day's has none.
pub(super) fn row_id(row: &Row) -> String {
    match row {
        Row::Day { .. } => String::new(),
        Row::Message { shown, .. } => anchor(&lasting(&shown.item)),
    }
}

/// An element id for a message, the same however it changes.
pub(super) fn anchor(at: &MessageAt) -> String {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    at.hash(&mut h);
    format!("smsg-{:x}", h.finish())
}

pub const CSS: &str = r#"
.sstream { position: relative; flex: 1; min-height: 0; display: flex; flex-direction: column; }
.sstream-scroll { flex: 1; min-height: 0; overflow-y: auto; padding: 10px 14px; }
.sstream-end { height: 1px; }
.sstream-row.marked .smsg { background: var(--mark); }
.sstream-view { position: relative; flex: 1; min-height: 0; display: flex; flex-direction: column; }
.sstream-back { position: absolute; left: 0; right: 0; bottom: 10px; display: flex; justify-content: center; z-index: 3; }
.sstream-back-pill { border: none; background: var(--accent); color: #fff; font-size: 12.5px; font-weight: 600; border-radius: 14px; padding: 4px 12px; box-shadow: 0 2px 6px rgba(0,0,0,.15); cursor: pointer; }
.sstream-older { display: flex; align-items: center; justify-content: center; gap: 10px; height: 36px; font-size: 12px; color: var(--faint); }
.sday { display: flex; align-items: center; gap: 10px; font-size: 12px; color: var(--faint); margin: 10px 0 6px; }
.sday::before, .sday::after { content: ""; flex: 1; height: 1px; background: var(--line-soft); }
.sdrop { position: absolute; left: 0; top: 0; right: 0; bottom: 0; margin: 6px; background: var(--accent-tint); border: 2px dashed var(--accent); border-radius: 8px; display: flex; align-items: center; justify-content: center; z-index: 5; }
.sdrop-card { background: var(--surface); border-radius: 12px; padding: 22px 30px; display: flex; flex-direction: column; align-items: center; gap: 4px; box-shadow: 0 12px 32px rgba(0,0,0,.18); color: var(--accent-ink); }
.sdrop-arrow { font-size: 30px; }
.sdrop-hint { font-size: 12px; opacity: .8; }
"#;

#[cfg(test)]
#[path = "social_stream_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "social_stream_days_tests.rs"]
mod days_tests;
