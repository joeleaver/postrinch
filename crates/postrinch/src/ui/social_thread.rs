//! The thread beside the stream, after the Social mockup: "Thread" and
//! its place with ✕, the message it answers with its day and time, "N
//! replies", the replies, and a composer that answers in the thread. Files
//! dropped on it join that composer's tray.

use std::cell::RefCell;

use rinch::prelude::*;
use rinch::{Effect, untracked};

use crate::social_compose::Composer;
use crate::social_stream::{LoadedThread, MessageAt};
use crate::social_stream_load::place_label;
use crate::social_stream_post::takes_chat;
use crate::social_stream_shown::{Shown, replies_line, when_of};
use crate::social_ui::place_ref;
use crate::state::State;
use crate::ui::social_composer::{Target, social_composer};
use crate::ui::social_message::{Context, social_message};
use crate::ui::social_scroll::{Ends, Moved, Scrolled, moved};
use crate::ui::social_stream::shown_stream;

/// The open thread, when the stream has loaded it.
pub fn shown_thread(state: State) -> Memo<Option<LoadedThread>> {
    let loaded = shown_stream(state);
    Memo::new(move || loaded.get().and_then(|l| l.thread))
}

#[component]
pub fn social_thread(state: State, composer: Composer) -> NodeHandle {
    let thread = shown_thread(state);
    let target = Memo::new(move || {
        thread
            .get()
            .filter(|t| takes_chat(&t.place))
            .map(|t| Target {
                place: place_ref(&t.place),
                reply_to: Some(t.at.id.clone()),
                placeholder: "Message the thread".into(),
            })
    });
    let open = Memo::new(move || target.get().is_some());
    // A thread's composer posts to the thread's place only.
    let choices = Memo::new(Vec::new);
    let at = Memo::new(move || thread.get().map(|t| t.at));
    Effect::new(move || {
        if let Some(at) = at.get() {
            let key = format!("{}|{}|{}", at.account, at.place, at.id);
            untracked(|| composer.write_for(&key));
            if let Some(t) = target.get()
                && t.reply_to.as_deref() == Some(at.id.as_str())
                && t.place.id == at.place
            {
                untracked(|| composer.resume(&t.write_to()));
            }
        }
    });
    let end = rsx! { div { class: "sstream-end" } };
    let scrolled = Scrolled::new(end.clone());
    let on_scroll = scrolled.clone();
    let scroller = rsx! {
        div { class: "sthread-scroll",
            onscroll: move |_: ScrollEvent| on_scroll.moved(),
            for t in thread.get() {
                div { key: thread_key(t), {messages(__scope, state, t.clone(), composer)} }
            }
            {end}
        }
    };
    scrolled.list_is(&scroller);
    let last: RefCell<Option<Ends>> = RefCell::new(None);
    Effect::new(move || {
        let Some(t) = thread.get() else { return };
        let newest = t.replies.last().unwrap_or(&t.root);
        let now = Ends {
            of: t.at.id.clone(),
            oldest: MessageAt::of(&t.root.item),
            newest: MessageAt::of(&newest.item),
        };
        let last = last.replace(Some(now.clone()));
        match moved(last.as_ref(), &now) {
            Moved::Opened => scrolled.to_end(),
            Moved::Arrived => scrolled.arrived(newest),
            Moved::Older | Moved::Same => scrolled.stay(),
        }
    });
    rsx! {
        div { class: "sthread",
            onfiledragenter: move || composer.dragging.set(open.get()),
            onfiledragleave: move || composer.dragging.set(false),
            ondropfiles: move |dropped: Vec<rinch::file::LocalFile>| {
                composer.dragging.set(false);
                if open.get() {
                    composer.attach(dropped);
                }
            },
            div { class: "sthread-head",
                h2 { "Thread"
                    span { class: "sthread-sub", {move || thread.get().map(|t| place_label(&t.place)).unwrap_or_default()} }
                }
                button { class: "sthread-close", title: "Close the thread", onclick: move || state.close_social_thread(), "\u{2715}" }
            }
            {scroller}
            div { class: "sdrop",
                style: {move || if composer.dragging.get() { "" } else { "display: none" }},
                div { class: "sdrop-card",
                    div { class: "sdrop-arrow", "\u{21e9}" }
                    b { "Drop to attach to a reply" }
                }
            }
            if open.get() {
                {social_composer(__scope, state, composer, target, choices)}
            }
        }
    }
}

/// The message answered, "N replies", and the replies.
#[component]
fn messages(state: State, t: LoadedThread, composer: Composer) -> NodeHandle {
    let context = Context {
        may_react: t.place.may_react,
        in_thread: true,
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
    let count = replies_line(t.replies.len()).map(|line| rsx! { div { class: "sday", {line} } });
    let replies: Vec<NodeHandle> = t
        .replies
        .iter()
        .map(|r| social_message(__scope, state, r.clone(), false, None, composer, context))
        .collect();
    rsx! {
        div {
            {root}
            {count}
            {replies}
        }
    }
}

/// Changes whenever anything shown in the thread does.
fn thread_key(t: &LoadedThread) -> String {
    std::iter::once(&t.root)
        .chain(t.replies.iter())
        .map(Shown::key)
        .collect::<Vec<_>>()
        .join("\n")
}

pub const CSS: &str = r#"
.sthread { position: relative; width: 360px; flex: none; display: flex; flex-direction: column; min-height: 0; border-left: 1px solid var(--line); background: var(--surface); }
.sthread-head { display: flex; align-items: center; gap: 10px; padding: 14px 14px 10px; border-bottom: 1px solid var(--line); }
.sthread-head h2 { flex: 1; margin: 0; font-size: 16px; font-weight: 600; }
.sthread-sub { color: var(--faint); font-size: 12.5px; font-weight: 400; margin-left: 8px; }
.sthread-close { display: flex; align-items: center; height: 30px; border: 1px solid var(--field); border-radius: 6px; background: var(--surface); color: var(--ink-2); font-size: 12.5px; padding: 0 10px; cursor: pointer; }
.sthread-scroll { flex: 1; min-height: 0; overflow-y: auto; padding: 10px 14px; }
"#;
