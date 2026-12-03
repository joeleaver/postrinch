//! A memo being written, after the authoring mockup: plain text, and the
//! pictures and files shown under it in a tray. Files dropped anywhere on
//! it, picked, or a picture pasted with Ctrl+V join the tray and upload as
//! they are added. A memo has no title (docs/ofscp.md "Writing"): the
//! commands refuse one.

use rinch::prelude::*;

use crate::social_writer::Writer;
use crate::social_writer_files::Goes;
use crate::ui::social_writer_article::file_tile;

#[component]
pub fn writer_memo(w: Writer) -> NodeHandle {
    rsx! {
        div { class: "swr-scroll",
            ondropfiles: move |files: Vec<rinch::file::LocalFile>| w.attach(files, Goes::After),
            div { class: "swr-ed swr-memo",
                div { class: "swr-memo-text", onkeydown: move |k: &KeyEventData| memo_keys(w, k),
                Textarea {
                    spellcheck: true,
                    autosize: true,
                    min_rows: Some(6),
                    placeholder: "Write the memo",
                    value_fn: move || w.body.get(),
                    oninput: move |v: String| w.typed_body(v),
                }
                }
                div { class: "stray swr-tray",
                    style: {move || if w.files.with(Vec::is_empty) { "display: none" } else { "" }},
                    for item in w.files.get() {
                        div { key: item.n.to_string(), {file_tile(__scope, w, item.clone())} }
                    }
                }
                div {
                    button { class: "social-btn", onclick: move || w.pick(Goes::After), "Add pictures or files" }
                }
            }
        }
    }
}

/// Ctrl+V in the memo's text also brings a picture on the clipboard under
/// it; the text box pastes any text itself.
fn memo_keys(w: Writer, k: &KeyEventData) -> bool {
    let paste = matches!(k.key.as_str(), "v" | "V") && (k.ctrl || k.meta) && !k.alt && !k.shift;
    if k.is_down() && paste {
        w.paste_picture();
    }
    false
}

pub const CSS: &str = r#"
.swr-memo { display: flex; flex-direction: column; gap: 10px; }
.swr-memo-text { width: 100%; }
"#;
