//! An article or memo in a stream: an article as a card (its kind, title,
//! the line under it, its cover small beside them) that opens it in the
//! reader; a memo as the short post it is, with a line that opens it
//! there. The reader is ui/social_reader.rs.

use rinch::prelude::*;

use crate::social_media::Media;
use crate::social_media_decode::Shape;
use crate::social_post::PostKind;
use crate::social_post_row::PostRow;
use crate::social_stream::MessageAt;
use crate::state::State;
use crate::ui::social_media::picture;

/// An article's card.
#[component]
pub fn article_card(
    state: State,
    row: PostRow,
    at: MessageAt,
    full: std::rc::Rc<dyn Fn(&Media)>,
) -> NodeHandle {
    let title = row
        .title
        .clone()
        .map(|t| rsx! { div { class: "spcard-title", {t} } });
    let line = row
        .line
        .clone()
        .map(|l| rsx! { div { class: "spcard-line", {l} } });
    let thumb = row.cover.clone().map(|media| {
        rsx! { div { class: "spcard-thumb", {picture(__scope, state, media, Shape::Pair, 0, full.clone())} } }
    });
    let opened = at.clone();
    rsx! {
        div { class: "spcard",
            button { class: "spcard-open", title: "Read the article",
                onclick: move || state.open_social_post(opened.clone()),
                div { class: "spcard-kind", {PostKind::Article.name()} }
                {title}
                {line}
                span { class: "spcard-read", "Read \u{203a}" }
            }
            {thumb}
        }
    }
}

/// The line under a memo that opens it in the reader.
#[component]
pub fn memo_opener(state: State, at: MessageAt) -> NodeHandle {
    rsx! {
        button { class: "spcard-memo", title: "Open the memo",
            onclick: move || state.open_social_post(at.clone()),
            {format!("{} \u{b7} Open \u{203a}", PostKind::Memo.name())}
        }
    }
}

pub const CSS: &str = r#"
.spcard { display: flex; align-items: stretch; gap: 10px; max-width: 560px; margin-top: 2px; border: 1px solid var(--line); border-radius: 8px; background: var(--surface); overflow: hidden; }
.spcard-open { flex: 1; min-width: 0; display: flex; flex-direction: column; align-items: flex-start; gap: 3px; padding: 9px 12px; border: none; background: none; font: inherit; color: var(--ink); text-align: left; cursor: pointer; }
.spcard-open:hover .spcard-title { color: var(--accent); }
.spcard-kind { font-size: 11.5px; color: var(--muted); }
.spcard-title { font-size: 15px; font-weight: 650; line-height: 1.3; }
.spcard-line { font-size: 13px; color: var(--ink-2); line-height: 1.4; }
.spcard-read { margin-top: 2px; font-size: 12.5px; font-weight: 600; color: var(--accent); }
.spcard-thumb { flex: none; width: 128px; }
.spcard-thumb .spic { width: 128px; height: 100%; min-height: 84px; border-radius: 0; }
.spcard-memo { display: block; margin-top: 4px; border: none; background: none; padding: 0; font-size: 12.5px; color: var(--accent); font-weight: 600; cursor: pointer; }
"#;
