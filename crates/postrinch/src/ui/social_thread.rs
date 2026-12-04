//! The thread beside the stream, after the Social mockup: "Thread" and
//! its place with ✕, the message it answers with its day and time, "N
//! replies", the replies, and a composer that answers in the thread. Files
//! dropped on it join that composer's tray.

use std::cell::RefCell;

use postrinch_store::{ContentKind, PlaceKind};
use rinch::prelude::*;
use rinch::{Effect, untracked};

use crate::social_compose::{Composer, WriteTo};
use crate::social_stream::{LoadedThread, MessageAt};
use crate::social_stream_shown::{Shown, replies_line, when_of};
use crate::social_thread_start::{Seeking, seeking_line};
use crate::social_ui::place_ref;
use crate::state::State;
use crate::ui::social_composer::{Target, Targets, social_composer};
use crate::ui::social_message::{Context, social_message};
use crate::ui::social_messages::composer_off;
use crate::ui::social_scroll::{Moved, Scrolled, Seen, moved};
use crate::ui::social_stream::shown_stream;

/// The open thread, when the stream of what is open now has loaded it.
/// The stream of what was open before may show until that is loaded, but
/// its thread was closed with it: a reload of it answering late, after
/// another view or tab (All channels' list included) was chosen, shows none.
pub fn shown_thread(state: State) -> Memo<Option<LoadedThread>> {
    let loaded = shown_stream(state);
    Memo::new(move || {
        loaded
            .get()
            .filter(|l| state.is_open_social(l))
            .and_then(|l| l.thread)
    })
}

#[component]
pub fn social_thread(state: State, composer: Composer) -> NodeHandle {
    let thread = shown_thread(state);
    let default = Memo::new(move || {
        let t = thread.get()?;
        t.place
            .takes_reply(ContentKind::Chat, &t.root.message().kind)
            .then(|| target_of(state, &t))
    });
    // A thread's messages go to its place only, so one it took before is
    // named as the thread is.
    let targets = Targets::new(composer, default, |to| named(to.clone(), String::new()));
    let target = targets.target;
    // While its account is signed out, the stream's notice stands in for
    // the composer, as in the stream.
    let off = Memo::new(move || {
        let t = thread.get()?;
        state
            .message_off(&t.place.place.account)
            .map(|_| place_ref(&t.place))
    });
    let mounted = Memo::new(move || targets.mounted.get() && off.get().is_none());
    // A thread's composer posts to the thread's place only.
    let choices = Memo::new(Vec::new);
    let key = Memo::new(move || thread.get().map(|t| written_for(&t)));
    Effect::new(move || {
        if let Some(key) = key.get() {
            let to = default.get().map(|t| t.to);
            untracked(|| composer.writes(&key, to));
        }
    });
    let end = rsx! { div { class: "sstream-end" } };
    let scrolled = Scrolled::new(end.clone());
    let on_scroll = scrolled.clone();
    let scroller = rsx! {
        div { class: "sthread-scroll",
            onscroll: move |_: ScrollEvent| {
                on_scroll.moved();
                state.social.pictures.look_soon();
            },
            for t in thread.get() {
                div { key: thread_key(t), {messages(__scope, state, t.clone(), composer)} }
            }
            {end}
        }
    };
    scrolled.list_is(&scroller);
    let last: RefCell<Option<Seen>> = RefCell::new(None);
    Effect::new(move || {
        let Some(t) = thread.get() else { return };
        let newest = t.replies.last().unwrap_or(&t.root);
        let shown = std::iter::once(&t.root).chain(&t.replies);
        let Some(now) = Seen::of(written_for(&t), shown) else {
            return;
        };
        let before = last.take();
        let moved = moved(before.as_ref(), &now);
        *last.borrow_mut() = Some(now.after(before));
        match moved {
            Moved::Opened => scrolled.to_end(),
            Moved::Arrived => scrolled.arrived(newest),
            Moved::Older | Moved::Same => scrolled.stay(),
        }
    });
    rsx! {
        div { class: "sthread",
            onfiledragenter: move || composer.dragging.set(mounted.get()),
            onfiledragleave: move || composer.dragging.set(false),
            ondropfiles: move |dropped: Vec<rinch::file::LocalFile>| {
                composer.dragging.set(false);
                if mounted.get() {
                    composer.attach(dropped);
                }
            },
            div { class: "sthread-head",
                h2 { "Thread"
                    span { class: "sthread-sub", {move || thread.get().map(|t| state.social_place_label(&t.place)).unwrap_or_default()} }
                }
                button { class: "sthread-close", title: "Close the thread", onclick: move || state.close_social_thread(), "\u{2715}" }
            }
            {scroller}
            div { class: "sdrop",
                style: {move || if composer.dragging.get() { "" } else { "display: none" }},
                div { class: "sdrop-card",
                    div { class: "sdrop-arrow", "\u{21e9}" }
                    b { {move || if composer.editing.get().is_some() {
                        "Drop to attach to the message you are editing"
                    } else {
                        "Drop to attach to a reply"
                    }} }
                }
            }
            if mounted.get() {
                {social_composer(__scope, state, composer, target, choices)}
            }
            for to in off.get() {
                div { key: to.id.clone(), {composer_off(__scope, state, to.clone())} }
            }
        }
    }
}

/// Where a reply in the thread goes: to the message it answers, whichever
/// of its messages it was opened from.
fn target_of(state: State, t: &LoadedThread) -> Target {
    let to = WriteTo {
        place: place_ref(&t.place),
        reply_to: Some(t.root.message().id.clone()),
    };
    named(to, state.social_place_label(&t.place))
}

fn named(to: WriteTo, label: String) -> Target {
    Target {
        to,
        label,
        placeholder: "Message the thread".into(),
        answering: None,
        replying: None,
    }
}

/// What the thread is of, which its composer writes for: the message it
/// answers.
fn written_for(t: &LoadedThread) -> String {
    crate::social_compose_held::thread_key(&MessageAt::of(&t.root.item))
}

/// The message answered, "N replies", and the replies.
#[component]
fn messages(state: State, t: LoadedThread, composer: Composer) -> NodeHandle {
    let context = Context {
        may_react: t.place.may_react,
        may_moderate: t.place.may_moderate,
        private: t.place.place.kind == PlaceKind::Conversation,
        in_thread: true,
        inline: false,
        may_edit: true,
    };
    let now = crate::dates::now();
    let root_when = when_of(t.root.message().created, &now);
    let root = social_message(
        __scope,
        state,
        t.root.clone(),
        false,
        Some(root_when),
        composer,
        context,
    );
    let start = t
        .root
        .item
        .apart
        .then(|| further_back(__scope, state, t.at.clone()));
    let count = replies_line(t.replies.len()).map(|line| rsx! { div { class: "sday", {line} } });
    let replies: Vec<NodeHandle> = t
        .replies
        .iter()
        .map(|r| social_message(__scope, state, r.clone(), false, None, composer, context))
        .collect();
    rsx! {
        div {
            {start}
            {root}
            {count}
            {replies}
        }
    }
}

/// Above a thread that begins further back than its place keeps: saying
/// so, and "Look further back", which fetches older pages until its start
/// is here (social_thread_start.rs).
#[component]
fn further_back(state: State, thread: MessageAt) -> NodeHandle {
    let seek = state.social.stream.seek;
    let now = Memo::new(move || {
        seek.with(|s| s.as_ref().filter(|s| s.thread == thread).map(|s| s.state))
    });
    let line = Memo::new(move || now.get().map(seeking_line).unwrap_or_default());
    let button = Memo::new(move || match now.get() {
        None | Some(Seeking::NotYet) => Some("Look further back"),
        Some(Seeking::Failed { retry: true }) => Some("Try again"),
        Some(Seeking::Looking | Seeking::Gone | Seeking::Failed { retry: false }) => None,
    });
    rsx! {
        div { class: "sthread-start",
            b { "Started further back" }
            span { "The start of this thread is older than what is kept here." }
            span { class: "sthread-seek", style: {move || if line.get().is_empty() { "display: none" } else { "" }},
                {move || line.get()}
            }
            if let Some(label) = button.get() {
                button { class: "sthread-look", onclick: move || state.seek_thread_start(), {label} }
            }
        }
    }
}

/// Changes whenever anything shown in the thread does.
fn thread_key(t: &LoadedThread) -> String {
    std::iter::once(t.place.may_react.to_string())
        .chain(
            std::iter::once(&t.root)
                .chain(t.replies.iter())
                .map(Shown::key),
        )
        .collect::<Vec<_>>()
        .join("\n")
}

pub const CSS: &str = r#"
.sthread { position: relative; width: 360px; flex: none; display: flex; flex-direction: column; min-height: 0; border-left: 1px solid var(--line); background: var(--surface); }
.sthread-head { display: flex; align-items: center; gap: 10px; padding: 14px 14px 10px; border-bottom: 1px solid var(--line); }
.sthread-head h2 { flex: 1; margin: 0; font-size: 16px; font-weight: 600; }
.sthread-sub { color: var(--faint); font-size: 12.5px; font-weight: 400; margin-left: 8px; }
.sthread-close { display: flex; align-items: center; height: 30px; border: 1px solid var(--field); border-radius: 6px; background: var(--surface); color: var(--ink-2); font-size: 12.5px; padding: 0 10px; cursor: pointer; }
.sthread-start { display: flex; flex-direction: column; gap: 6px; border: 1px dashed var(--field); border-radius: 8px; padding: 10px 12px; margin: 4px 0 10px; font-size: 12.5px; color: var(--muted); }
.sthread-start b { color: var(--ink-2); font-weight: 600; }
.sthread-seek { color: var(--ink-2); }
.sthread-look { align-self: flex-start; height: 28px; border: 1px solid var(--field); border-radius: 6px; background: var(--surface); color: var(--ink-2); font-size: 12.5px; padding: 0 10px; cursor: pointer; }
.sthread-scroll { flex: 1; min-height: 0; overflow-y: auto; padding: 10px 14px; }
"#;

#[cfg(test)]
#[path = "social_thread_tests.rs"]
mod tests;
