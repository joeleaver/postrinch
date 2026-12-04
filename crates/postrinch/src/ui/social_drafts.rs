//! Drafts, after the authoring mockup: "Drafts · what you are writing"
//! with ✎ New post, the articles and memos being written and the replies
//! and messages left unsent in a composer as a list (social_drafts.rs),
//! an article's cover drawn small in its row, and beside the list the
//! article or memo chosen, open in the editor (ui/social_writer.rs). A
//! reply or message chosen opens its place (social_drafts_open.rs). ✕ on
//! a row, shown while it is hovered or chosen, discards its draft after
//! asking, whether or not it can be opened.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use postrinch_store::DraftMedia;
use rinch::Effect;
use rinch::prelude::*;

use crate::off_window::off_thread;
use crate::social_compose_draft::seen;
use crate::social_drafts::{DraftRow, draft_rows};
use crate::social_writer_places::writes_posts;
use crate::state::State;
use crate::ui::social_discard_ask::discard_ask;
use crate::ui::social_writer::social_writer;

#[component]
pub fn social_drafts(state: State) -> NodeHandle {
    let social = state.social;
    let writer = social.writer;
    let rows = Memo::new(move || {
        let drafts = social.drafts.get()?;
        let places = writer.places.get();
        let name = move |account: &str, user: &str| state.person_name(account, user);
        Some(draft_rows(&drafts, &places, &name, &crate::dates::now()))
    });
    let ids = Memo::new(move || {
        rows.get()
            .unwrap_or_default()
            .into_iter()
            .map(|r| r.id)
            .collect::<Vec<_>>()
    });
    let none = Memo::new(move || rows.get().is_some_and(|r| r.is_empty()));
    let posts = Memo::new(move || writer.places.with(|p| writes_posts(p)));
    let writing = Memo::new(move || writer.open.get());
    // The row whose ✕ is asking first.
    let asking: Signal<Option<String>> = Signal::new(None);
    rsx! {
        div { class: "sdrafts",
            div { class: "sdrafts-list",
                div { class: "social-head",
                    div { class: "social-head-row",
                        h2 { class: "social-title",
                            span { class: "social-name", "Drafts" }
                            span { class: "social-sub", "what you are writing" }
                        }
                        if posts.get() {
                            button { class: "social-ghost", title: "Write an article or a memo",
                                onclick: move || state.new_post(),
                                "\u{270e} New post"
                            }
                        }
                    }
                }
                div { class: "sdrafts-scroll", role: "list", aria-label: "Drafts",
                    if none.get() {
                        div { class: "sdrafts-none", "Nothing being written. Articles and memos you start, and replies and messages you leave unsent, are kept here until they go." }
                    }
                    for id in ids.get() {
                        div { key: id.clone(), {draft_row(__scope, state, rows, asking, id.clone())} }
                    }
                }
            }
            if writing.get() {
                {social_writer(__scope, state)}
            } else {
                div { class: "sdrafts-hint", "Choose a draft to go on writing it." }
            }
        }
    }
}

/// The row of draft `id`: its kind, where it goes and when it was saved,
/// its title and first words, and an article's cover drawn small. What it
/// says follows its draft. ✕ asks, in the row, before discarding it;
/// `asking` is the row asking.
#[component]
fn draft_row(
    state: State,
    rows: Memo<Option<Vec<DraftRow>>>,
    asking: Signal<Option<String>>,
    id: String,
) -> NodeHandle {
    let writer = state.social.writer;
    let row = {
        let id = id.clone();
        Memo::new(move || {
            rows.get()
                .unwrap_or_default()
                .into_iter()
                .find(|r| r.id == id)
        })
    };
    let chosen = {
        let id = id.clone();
        Memo::new(move || writer.open.get() && writer.draft.with(|d| d.as_deref() == Some(&*id)))
    };
    let asked = {
        let id = id.clone();
        Memo::new(move || asking.with(|a| a.as_deref() == Some(&*id)))
    };
    let cover = Memo::new(move || row.get().and_then(|r| r.cover));
    let thumb = cover_thumb(cover);
    let question = Memo::new(|| "Discard this draft? It can\u{2019}t be undone.".to_owned());
    let keep = Memo::new(|| "Keep");
    let discard = Memo::new(|| "Discard");
    let (open, ask, gone) = (id.clone(), id.clone(), id);
    rsx! {
        div {
            class: {move || if chosen.get() { "sdraft chosen" } else { "sdraft" }},
            role: "listitem",
            div { class: "sdraft-open", onclick: move || state.open_listed_draft(&open),
                div { class: "sdraft-top",
                    b { {move || row.get().map(|r| r.kind).unwrap_or_default()} }
                    span { {move || row.get().map(|r| format!("\u{b7} {}", r.place)).unwrap_or_default()} }
                    time { {move || row.get().map(|r| r.when).unwrap_or_default()} }
                }
                div { class: "sdraft-words",
                    div { class: "sdraft-title", {move || row.get().map(|r| r.title).unwrap_or_default()} }
                    div { class: "sdraft-snip", {move || row.get().map(|r| r.snippet).unwrap_or_default()} }
                }
                for (n, src) in thumb.get() {
                    img { key: n, class: "sdraft-thumb", src: src.to_string(), alt: "" }
                }
            }
            button { class: "sdraft-x", title: "Discard this draft", aria-label: "Discard this draft",
                onclick: move || asking.set(Some(ask.clone())),
                "\u{2715}"
            }
            if asked.get() {
                div { class: "sdraft-ask",
                    {discard_ask(__scope, question, keep, discard, move || asking.set(None), {
                        let gone = gone.clone();
                        move || {
                            asking.set(None);
                            state.discard_listed_draft(&gone);
                        }
                    })}
                }
            }
        }
    }
}

/// A cover drawn: its drawing's number, the cover, and its picture if it
/// is one.
type Drawing = (u64, DraftMedia, Option<Arc<str>>);

/// Each drawing of a cover's number, so a later one is never replaced by
/// an earlier that took longer.
static DRAWINGS: AtomicU64 = AtomicU64::new(1);

/// `cover` drawn as the editor draws it, from the draft's kept bytes, off
/// the window's thread: numbered by its drawing, so a row keys its
/// picture by drawing. Nothing while there is no cover, or it isn't a
/// picture.
fn cover_thumb(cover: Memo<Option<DraftMedia>>) -> Memo<Option<(u64, Arc<str>)>> {
    let drawn: Signal<Option<Drawing>> = Signal::new(None);
    Effect::new(move || {
        let Some(media) = cover.get() else {
            return;
        };
        let Some(commands) = crate::actions::commands() else {
            return;
        };
        let commands = (*commands).clone();
        let n = DRAWINGS.fetch_add(1, Ordering::Relaxed);
        let asked = media.clone();
        off_thread(
            "social-draft-cover",
            move || seen(&commands, &media).1,
            // Sent, not run on the window's thread: the signal's own
            // window takes it, as many as there are.
            move |picture: Result<Option<Arc<str>>, String>| {
                let picture = picture.unwrap_or_else(|error| {
                    tracing::warn!(error, "a draft's cover could not be drawn");
                    None
                });
                drawn.update_send(move |d| {
                    if d.as_ref().is_none_or(|(was, _, _)| *was < n) {
                        *d = Some((n, asked, picture));
                    }
                });
            },
        );
    });
    Memo::new(move || {
        let cover = cover.get()?;
        drawn.with(|d| {
            let (n, media, picture) = d.as_ref()?;
            (*media == cover).then(|| picture.clone().map(|p| (*n, p)))?
        })
    })
}

pub const CSS: &str = r#"
.sdrafts { flex: 1; min-width: 0; min-height: 0; display: flex; }
.sdrafts-list { width: 320px; flex: none; display: flex; flex-direction: column; min-height: 0; border-right: 1px solid var(--line); }
.sdrafts-scroll { flex: 1; min-height: 0; overflow-y: auto; }
.sdrafts-none { padding: 18px 16px; color: var(--muted); font-size: 13px; }
.sdrafts-hint { flex: 1; display: flex; align-items: center; justify-content: center; padding: 24px; color: var(--muted); font-size: 13px; }
.sdrafts > .swr { flex: 1; min-width: 0; }
.sdraft { position: relative; border-bottom: 1px solid var(--line-soft); }
.sdraft-open { padding: 10px 14px; cursor: pointer; display: grid; grid-template-columns: 1fr auto; column-gap: 10px; }
.sdraft:hover { background: var(--hover); }
.sdraft.chosen { background: var(--accent-tint); }
.sdraft-x { position: absolute; right: 8px; top: 6px; width: 24px; height: 24px; padding: 0; display: flex; align-items: center; justify-content: center; opacity: 0; border: 0; border-radius: 5px; background: transparent; color: var(--muted); font-size: 12px; cursor: pointer; }
.sdraft:hover .sdraft-x, .sdraft.chosen .sdraft-x, .sdraft-x:focus { opacity: 1; }
.sdraft-x:hover { background: var(--line-soft); color: var(--ink); }
/* ✕ shows where the date is, as a sidebar row's ✎ shows in place of its count. */
.sdraft:hover .sdraft-top time, .sdraft.chosen .sdraft-top time { visibility: hidden; }
.sdraft-ask { padding: 0 14px 10px; }
.sdraft-top { grid-column: 1 / -1; display: flex; gap: 6px; align-items: center; font-size: 12.5px; color: var(--muted); }
.sdraft-top b { color: var(--ink); }
.sdraft-top time { margin-left: auto; }
.sdraft-title { font-weight: 600; margin: 2px 0; }
.sdraft-words { min-width: 0; }
.sdraft-snip { color: var(--muted); font-size: 13px; max-height: 36px; overflow: hidden; }
.sdraft-thumb { width: 64px; height: 48px; border-radius: 6px; object-fit: cover; align-self: start; margin-top: 2px; }
"#;

#[cfg(test)]
#[path = "social_drafts_tests.rs"]
mod tests;
