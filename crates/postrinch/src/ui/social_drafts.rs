//! Drafts, after the authoring mockup: "Drafts · what you are writing"
//! with ✎ New post, the articles and memos being written as a list
//! (social_drafts.rs), and beside it the one chosen, open in the editor
//! (ui/social_writer.rs).

use rinch::prelude::*;

use crate::social_drafts::{DraftRow, draft_rows};
use crate::social_writer_places::writes_posts;
use crate::state::State;
use crate::ui::social_writer::social_writer;

#[component]
pub fn social_drafts(state: State) -> NodeHandle {
    let social = state.social;
    let writer = social.writer;
    let rows = Memo::new(move || {
        let drafts = social.drafts.get()?;
        let places = writer.places.get();
        Some(draft_rows(&drafts, &places, &crate::dates::now()))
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
                        div { class: "sdrafts-none", "Nothing being written. Articles and memos you start are kept here until you publish them." }
                    }
                    for id in ids.get() {
                        div { key: id.clone(), {draft_row(__scope, state, rows, id.clone())} }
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
/// its title and first words. What it says follows its draft.
#[component]
fn draft_row(state: State, rows: Memo<Option<Vec<DraftRow>>>, id: String) -> NodeHandle {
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
    rsx! {
        div {
            class: {move || if chosen.get() { "sdraft chosen" } else { "sdraft" }},
            role: "listitem",
            onclick: move || state.open_listed_draft(&id),
            div { class: "sdraft-top",
                b { {move || row.get().map(|r| r.kind).unwrap_or_default()} }
                span { {move || row.get().map(|r| format!("\u{b7} {}", r.place)).unwrap_or_default()} }
                time { {move || row.get().map(|r| r.when).unwrap_or_default()} }
            }
            div { class: "sdraft-title", {move || row.get().map(|r| r.title).unwrap_or_default()} }
            div { class: "sdraft-snip", {move || row.get().map(|r| r.snippet).unwrap_or_default()} }
        }
    }
}

pub const CSS: &str = r#"
.sdrafts { flex: 1; min-width: 0; min-height: 0; display: flex; }
.sdrafts-list { width: 320px; flex: none; display: flex; flex-direction: column; min-height: 0; border-right: 1px solid var(--line); }
.sdrafts-scroll { flex: 1; min-height: 0; overflow-y: auto; }
.sdrafts-none { padding: 18px 16px; color: var(--muted); font-size: 13px; }
.sdrafts-hint { flex: 1; display: flex; align-items: center; justify-content: center; padding: 24px; color: var(--muted); font-size: 13px; }
.sdrafts > .swr { flex: 1; min-width: 0; }
.sdraft { padding: 10px 14px; border-bottom: 1px solid var(--line-soft); cursor: pointer; }
.sdraft:hover { background: var(--hover); }
.sdraft.chosen { background: var(--accent-tint); }
.sdraft-top { display: flex; gap: 6px; align-items: center; font-size: 12.5px; color: var(--muted); }
.sdraft-top b { color: var(--ink); }
.sdraft-top time { margin-left: auto; }
.sdraft-title { font-weight: 600; margin: 2px 0; }
.sdraft-snip { color: var(--muted); font-size: 13px; max-height: 36px; overflow: hidden; }
"#;
