//! The article and memo editor, in Social's main pane while something is
//! being written (docs/ofscp.md "Writing", the authoring mockup): its bar,
//! the article or the memo, and a foot saying how it is written and what
//! is still joining or going up; or, in their place, Preview
//! (ui/social_writer_preview.rs).

use postrinch_store::ContentKind;
use rinch::prelude::*;

use crate::social_writer::Writer;
use crate::social_writer_body::reading;
use crate::social_writer_files::{Goes, files_status};
use crate::state::State;
use crate::ui::social_writer_article::writer_article;
use crate::ui::social_writer_bar::writer_bar;
use crate::ui::social_writer_memo::writer_memo;
use crate::ui::social_writer_preview::writer_preview;

/// What an article's foot says of how it is written.
const ARTICLE_FOOT: &str = "Written as Markdown. Pictures go where the caret is; videos and \
    other files are shown after the text, until rinch\u{2019}s editor can place a video \
    (rinch#3091). Everything uploads as you add it.";

/// What an article's foot says of how it is written, editing it once
/// published: what is added goes up with the edit.
const ARTICLE_EDIT_FOOT: &str = "Written as Markdown. Pictures go where the caret is; videos and \
    other files are shown after the text (rinch#3091). What you add uploads when you save.";

/// What a memo's foot says of what it is.
const MEMO_FOOT: &str = "A memo is a short post: plain text, and pictures shown under it.";

#[component]
pub fn social_writer(state: State) -> NodeHandle {
    let w = state.social.writer;
    let article = Memo::new(move || w.kind.get() == ContentKind::Article);
    let previewing = Memo::new(move || w.preview.with(Option::is_some));
    rsx! {
        div { class: "swr",
            // The editor stays behind Preview as it was, its caret and
            // undo kept.
            div { style: {move || if previewing.get() { "display: none" } else { "display: contents" }},
                {writer_bar(__scope, state)}
                if article.get() {
                    div { class: "swr-main",
                        // A file dropped beside the body, not on it, goes after the text.
                        ondropfiles: move |files: Vec<rinch::file::LocalFile>| w.attach(files, Goes::After),
                        {writer_article(__scope, w)}
                    }
                } else {
                    div { class: "swr-main", {writer_memo(__scope, w)} }
                }
                {foot(__scope, w, article)}
            }
            if previewing.get() {
                {writer_preview(__scope, state)}
            }
        }
    }
}

/// The foot: how it is written, how long an article is, and what is still
/// being read or uploaded.
fn foot(__scope: &mut RenderScope, w: Writer, article: Memo<bool>) -> NodeHandle {
    let length = Memo::new(move || w.body.with(|b| reading(b)));
    let status = Memo::new(move || status_line(w));
    rsx! {
        div { class: "swr-foot",
            span { class: "swr-foot-says",
                {move || match (article.get(), w.is_editing()) {
                    (true, false) => ARTICLE_FOOT,
                    (true, true) => ARTICLE_EDIT_FOOT,
                    (false, _) => MEMO_FOOT,
                }}
            }
            span { class: "swr-foot-status", {move || status.get()} }
            span { class: "swr-foot-length",
                style: {move || if article.get() { "" } else { "display: none" }},
                {move || length.get()}
            }
        }
    }
}

/// What is still joining or going up, if anything.
fn status_line(w: Writer) -> String {
    let joining = w.joining.get();
    let uploading = if joining > 0 { None } else { w.uploading() };
    files_status(joining, uploading)
}

pub const CSS: &str = r#"
.swr { display: flex; flex-direction: column; height: 100%; min-height: 0; background: var(--surface); }
.swr-main { flex: 1; min-height: 0; display: flex; flex-direction: column; }
.swr-foot { display: flex; align-items: baseline; gap: 12px; padding: 7px 16px; border-top: 1px solid var(--line-soft); font-size: 11.5px; color: var(--faint); flex: none; }
.swr-foot-says { flex: 1; min-width: 0; }
.swr-foot-status { color: var(--muted); white-space: nowrap; }
.swr-foot-length { white-space: nowrap; }
"#;

#[cfg(test)]
#[path = "social_writer_tests.rs"]
mod tests;
