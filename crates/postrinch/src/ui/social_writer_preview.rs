//! Preview in the editor's place, after the authoring mockup: its bar
//! ("Preview — as readers will see it in <place>", Back to editing, and
//! Publish rightmost, or Save for a published post being edited) over the post as the reader shows it
//! (ui/social_reader_post.rs). The editor waits behind it, as it was.

use rinch::prelude::*;

use crate::state::State;
use crate::ui::social_reader_post::post_view;

#[component]
pub fn writer_preview(state: State) -> NodeHandle {
    let w = state.social.writer;
    let place = Memo::new(move || w.preview.with(|p| p.as_ref().map(|p| p.place.clone())));
    let key = Memo::new(move || {
        let shown = w.preview.get()?;
        let key = crate::social_stream_shown::hash(&format!("{shown:?}"));
        Some((key, shown))
    });
    rsx! {
        div { class: "swr-preview",
            div { class: "swr-bar",
                b { "Preview" }
                span { class: "swr-preview-where",
                    {move || match place.get() {
                        Some(place) if !place.is_empty() => format!("\u{2014} as readers will see it in {place}"),
                        _ => "\u{2014} as readers will see it".to_owned(),
                    }}
                }
                span { class: "swr-gap" }
                for error in w.error.get() {
                    span { key: error.clone(), class: "swr-error", role: "alert", {error.clone()} }
                }
                for ended in w.ended.get() {
                    span { key: ended.clone(), class: "swr-ended", role: "status", {ended.clone()} }
                }
                button { class: "social-btn", onclick: move || w.back_to_editing(), "Back to editing" }
                button { class: "social-btn filled", onclick: move || state.publish_post(),
                    disabled: {move || w.ended.with(Option::is_some)},
                    {move || if w.is_editing() { "Save" } else { "Publish" }}
                }
            }
            div { class: "spost-scroll",
                onscroll: move |_: ScrollEvent| state.social.pictures.look_soon(),
                for (k, shown) in key.get() {
                    div { key: k, {post_view(__scope, state, shown.clone())} }
                }
            }
        }
    }
}

pub const CSS: &str = r#"
.swr-preview { flex: 1; min-height: 0; display: flex; flex-direction: column; }
.swr-preview-where { color: var(--muted); font-size: 13px; min-width: 0; }
"#;
