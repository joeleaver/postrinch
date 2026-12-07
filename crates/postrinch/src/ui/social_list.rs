//! A view read as a list with a reader, after the Social mockup's "Articles,
//! list and reader" and "Home" (social_list.rs says what it is): its posts
//! newest first under the view's header, at the list's width, the reader
//! beside it. Each row is a post's head, its time, its title and a line of
//! it, its cover small beside them; an unread one has a dot before its
//! title, and the one open in the reader is chosen. A click opens the post
//! in the reader. Scrolled near its end, or too short to scroll, the list
//! shows more of what the store holds; at its foot "Look further back" asks
//! the providers for a page more. A load that fails, and a list with
//! nothing in it, say so.

use std::cell::{Cell, OnceCell};
use std::collections::HashSet;
use std::rc::Rc;

use postrinch_commands::HOME;
use postrinch_model::name_for_window;
use rinch::prelude::*;
use rinch::{Effect, untracked};

use crate::social_list_row::{Head, ListRow, rows, unread};
use crate::social_media_decode::Shape;
use crate::social_stream::{Loaded, MessageAt};
use crate::social_stream_older::Line;
use crate::social_stream_shown::initial;
use crate::state::State;
use crate::ui::social_face::face;
use crate::ui::social_media::picture;
use crate::ui::social_sidebar::square;

/// How near its end, in pixels, the list is scrolled before it shows more.
const NEAR_END: f64 = 120.0;

#[component]
pub fn social_list(state: State) -> NodeHandle {
    let loaded = Memo::new(move || state.shown_list());
    let home = Memo::new(move || state.social.open.get() == HOME);
    let rows = Memo::new(move || {
        let now = crate::dates::now();
        (loaded.get())
            .map(|l| rows(&l, home.get(), &now))
            .unwrap_or_default()
    });
    let unread = Memo::new(move || loaded.get().as_ref().map(unread).unwrap_or_default());
    let failed = Memo::new(move || state.social.stream.failed.get());
    let empty = Memo::new(move || {
        !failed.get() && rows.get().is_empty() && loaded.get().is_some_and(|l| !l.older)
    });
    let list: Rc<OnceCell<NodeHandle>> = Rc::default();
    let on_scroll = list.clone();
    let load = Signal::new(0_u64);
    let loads = Memo::new(move || vec![load.get()]);
    let on_laid_out = list.clone();
    let scroller = rsx! {
        div { class: "slist-scroll",
            onscroll: move |_: ScrollEvent| {
                state.social.pictures.look_soon();
                moved(state, &on_scroll);
            },
            if failed.get() {
                div { class: "slist-failed",
                    span { "Couldn't load the posts." }
                    button { class: "social-btn", onclick: move || state.load_social_list_again(), "Try again" }
                }
            }
            if empty.get() {
                div { class: "social-unmade slist-empty", {move || empty_line(home.get())} }
            }
            for row in rows.get() {
                div { key: row.key.clone(),
                    {list_row(__scope, state, row.clone(), unread)}
                }
            }
            {older_foot(__scope, state, loaded)}
            for n in loads.get() {
                div { key: n, {load_mark(__scope, state, on_laid_out.clone())} }
            }
        }
    };
    let _ = list.set(scroller.clone());
    Effect::new(move || {
        if loaded.get().is_some() {
            untracked(|| load.update(|n| *n += 1));
        }
    });
    rsx! {
        div { class: "slist", {scroller} }
    }
}

/// The list was scrolled or laid out: tell where it is.
fn moved(state: State, list: &OnceCell<NodeHandle>) {
    let Some(list) = list.get() else {
        return;
    };
    let top = list.scroll_top();
    let left = list.scroll_height() - list.client_height() - top;
    state.social_list_moved(top > 0.0, left < NEAR_END);
}

/// One post's row.
#[component]
fn list_row(state: State, row: ListRow, unread: Memo<HashSet<MessageAt>>) -> NodeHandle {
    let (at, opened) = (row.at.clone(), row.at.clone());
    let head = head(__scope, state, &row.head);
    // The dot before the first of the title and the line.
    let title = row.title.clone().map(|t| {
        rsx! { div { class: "slist-title", span { class: "slist-dot" } {t} } }
    });
    let dotted = title.is_none();
    let line = row.line.clone().map(|l| {
        rsx! { div { class: "slist-line",
            if dotted { span { class: "slist-dot" } }
            {l}
        } }
    });
    let thumb = row.thumb.clone().map(|media| {
        let at = row.at.clone();
        let open: Rc<dyn Fn(&crate::social_media::Media)> =
            Rc::new(move |_| state.open_social_post(at.clone()));
        rsx! { div { class: "slist-thumb", {picture(__scope, state, media, Shape::Pair, 0, open)} } }
    });
    rsx! {
        div {
            class: {move || row_class(state, unread, &at)},
            onclick: move || state.open_social_post(opened.clone()),
            div { class: "slist-top",
                {head}
                span { class: "slist-time", {row.time.clone()} }
            }
            div { class: "slist-text", {title} {line} }
            {thumb}
        }
    }
}

/// A row's class: whether its post is unread, and whether it is the one
/// open in the reader.
fn row_class(state: State, unread: Memo<HashSet<MessageAt>>, at: &MessageAt) -> String {
    let mut class = String::from("slist-row");
    if unread.get().contains(at) {
        class.push_str(" unread");
    }
    if state.social.reader.open.with(|o| o.as_ref() == Some(at)) {
        class.push_str(" chosen");
    }
    class
}

/// What a row's first line says before its time.
fn head(__scope: &mut RenderScope, state: State, head: &Head) -> NodeHandle {
    match head {
        Head::Author { actor, name, kind } => {
            let face = face(__scope, state, actor, initial(actor), "slist-av");
            rsx! {
                span { class: "slist-head",
                    {face}
                    b { {name.clone()} }
                    span { class: "slist-kind", {kind.name()} }
                }
            }
        }
        Head::Place { group, channel } => {
            // "Group › channel", or the channel alone without a group.
            let named: Vec<NodeHandle> = match group {
                Some(g) => vec![
                    square(__scope, g, "social-square slist-square"),
                    rsx! { b { {name_for_window(&g.name)} } },
                    rsx! { span { {format!("\u{203a} {channel}")} } },
                ],
                None => vec![rsx! { b { {channel.clone()} } }],
            };
            rsx! { span { class: "slist-head", {named} } }
        }
    }
}

/// What a list with no posts says.
fn empty_line(home: bool) -> &'static str {
    if home {
        "No posts from the channels you follow yet."
    } else {
        "No posts here yet."
    }
}

/// The line at the list's foot about older posts: while a provider is
/// asked, when it could not be, and "Look further back" once all the store
/// holds shows.
#[component]
fn older_foot(state: State, loaded: Memo<Option<Loaded>>) -> NodeHandle {
    let line = Memo::new(move || state.social.stream.older.with(|o| o.line()));
    let further = Memo::new(move || {
        loaded
            .get()
            .is_some_and(|l| state.social.stream.older.with(|o| o.further(&l)).is_some())
    });
    rsx! {
        div { class: "slist-older",
            style: {move || if line.get().is_some() || further.get() { "" } else { "display: none" }},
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

/// A mark made anew for each load of the list, so that its first layout is
/// told even when nothing in it moved: a list too short to scroll shows
/// more then.
#[component]
fn load_mark(state: State, list: Rc<OnceCell<NodeHandle>>) -> NodeHandle {
    let mark = rsx! { div { class: "slist-mark" } };
    let bounds = mark.bounds_signal();
    let told = Cell::new(false);
    Effect::new(move || {
        let laid_out = bounds.with(|b| b.width > 0.0);
        if laid_out && !told.replace(true) {
            untracked(|| moved(state, &list));
        }
    });
    mark
}

/// Beside a list while no post is open in the reader.
#[component]
pub fn no_post() -> NodeHandle {
    rsx! { div { class: "slist-none", "Choose a post to read it." } }
}

pub const CSS: &str = r#"
.social-pane.listing { flex: none; width: 320px; }
.beside .social-pane.listing { flex: 1; width: auto; }
.slist { flex: 1; min-height: 0; display: flex; flex-direction: column; }
.slist-scroll { flex: 1; min-height: 0; overflow-y: auto; }
.slist-row { padding: 10px 14px; border-bottom: 1px solid var(--line-soft); cursor: pointer; display: grid; grid-template-columns: 1fr auto; gap: 0 10px; }
.slist-row:hover { background: var(--row-hover); }
.slist-row.chosen { background: var(--accent-tint); }
.slist-top { grid-column: 1 / -1; display: flex; gap: 6px; align-items: center; font-size: 12.5px; color: var(--muted); }
.slist-head { display: contents; }
.slist-head b { color: var(--ink); font-weight: 600; }
.slist-time { margin-left: auto; white-space: nowrap; }
.slist-av { width: 18px; height: 18px; border-radius: 50%; flex-shrink: 0; color: #fff; font-weight: 700; font-size: 9px; display: flex; align-items: center; justify-content: center; }
.social-square.slist-square { width: 16px; height: 16px; font-size: 9px; }
.slist-kind { font-size: 11px; text-transform: uppercase; letter-spacing: .04em; color: var(--faint); }
.slist-text { min-width: 0; }
.slist-title { font-weight: 600; margin: 2px 0; color: var(--ink); }
.slist-line { color: var(--muted); font-size: 13px; display: -webkit-box; -webkit-line-clamp: 2; -webkit-box-orient: vertical; overflow: hidden; }
.slist-dot { display: none; width: 7px; height: 7px; border-radius: 50%; background: var(--accent); margin-right: 6px; vertical-align: 2px; }
.slist-row.unread .slist-dot { display: inline-block; }
.slist-thumb { width: 64px; height: 48px; grid-row: 2 / span 2; grid-column: 2; border-radius: 6px; overflow: hidden; }
.slist-thumb .spic { width: 64px; height: 48px; min-height: 0; border-radius: 6px; }
.slist-failed { display: flex; align-items: center; gap: 10px; padding: 10px 14px; font-size: 13px; color: var(--ink-2); border-bottom: 1px solid var(--line-soft); }
.slist-empty { padding: 40px 24px; }
.slist-older { display: flex; align-items: center; justify-content: center; gap: 10px; height: 44px; font-size: 12px; color: var(--faint); }
.slist-mark { height: 1px; }
.slist-none { flex: 1; min-width: 0; display: flex; align-items: center; justify-content: center; padding: 24px; color: var(--muted); font-size: 13px; text-align: center; border-left: 1px solid var(--line); }
"#;

#[cfg(test)]
#[path = "social_list_tests.rs"]
mod tests;
