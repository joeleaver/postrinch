//! A picture full size over the window, after the Social mockup: the
//! picture, whose it is and where, which of how many, and what can be done
//! with it. ✕, Escape or a click beside it closes it; the arrows go
//! through its message's pictures.

use rinch::prelude::*;

use crate::social_media::Media;
use crate::social_media_decode::Shape;
use crate::social_pictures::{Pic, pic_key};
use crate::state::State;
use crate::ui::social_media::said;

#[component]
pub fn social_lightbox(state: State) -> NodeHandle {
    let picture = Memo::new(move || state.social.full.get().map(|f| f.picture().clone()));
    let caption = Memo::new(move || {
        state
            .social
            .full
            .get()
            .map(|f| f.caption)
            .unwrap_or_default()
    });
    let of = Memo::new(move || state.social.full.get().and_then(|f| f.of()));
    state.follow_full();
    rsx! {
        div { class: "sfull", role: "dialog", aria-label: "Picture",
            style: {move || if picture.get().is_some() { "" } else { "display: none" }},
            div { class: "sfull-behind", onclick: move || state.close_full() }
            for media in picture.get() {
                div { key: media.key.clone(), class: "sfull-shown", {shown(__scope, state, media.clone())} }
            }
            div { class: "sfull-cap",
                span { {move || caption.get()} }
                if of.get().is_some() {
                    span { {move || of.get().unwrap_or_default()} }
                }
                for media in picture.get() {
                    div { key: media.key.clone(), class: "sfull-acts", {acts(__scope, state, media.clone())} }
                }
            }
            button { class: "sfull-x", title: "Close", onclick: move || state.close_full(), "\u{2715}" }
        }
    }
}

/// The picture, or what is said until it is here.
#[component]
fn shown(state: State, media: Media) -> NodeHandle {
    let key = pic_key(&media, Shape::Full);
    let pic = Memo::new(move || state.social.pictures.pics.with(|p| p.get(&key).cloned()));
    let ready = Memo::new(move || match pic.get() {
        Some(Pic::Ready {
            src, width, height, ..
        }) => Some((src, width, height)),
        _ => None,
    });
    let (name, line) = (media.name.clone(), media.clone());
    let node = rsx! {
        div { class: "sfull-pic",
            for (src, width, height) in ready.get() {
                img { key: src.clone(), src: src.clone(), alt: name.clone(),
                    style: size(width, height) }
            }
            if ready.get().is_none() {
                span { {move || match pic.get() {
                    Some(Pic::Not(trouble)) => said(&line, trouble),
                    _ => format!("Loading {}", line.line()),
                }} }
            }
        }
    };
    state
        .social
        .pictures
        .shows(media, Shape::Full, node.clone());
    node
}

/// A picture's own size, or the largest of its proportions that leaves room
/// for what is around it.
fn size(width: u32, height: u32) -> String {
    let ratio = f64::from(width) / f64::from(height.max(1));
    format!(
        "width: min({width}px, 86vw, calc((100vh - 170px) * {ratio:.4})); aspect-ratio: {width} / {height};"
    )
}

/// Save…, Copy, and Open in browser for one that has an address.
#[component]
fn acts(state: State, media: Media) -> NodeHandle {
    let (save, copy) = (media.clone(), media.clone());
    let posted = media.posted().map(|p| p.media.url.clone());
    let browser = posted.clone().map(|url| {
        rsx! { button { class: "sfull-act", onclick: move || crate::links::open(&url), "Open in browser" } }
    });
    let save = posted.is_some().then(|| {
        rsx! { button { class: "sfull-act", onclick: move || state.save_social_file(&save), "Save\u{2026}" } }
    });
    rsx! {
        div { class: "sfull-acts",
            {save}
            button { class: "sfull-act", onclick: move || state.copy_social_picture(&copy), "Copy" }
            {browser}
        }
    }
}

pub const CSS: &str = r#"
.sfull { position: fixed; left: 0; top: 36px; right: 0; bottom: 0; z-index: 50; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 12px; padding: 48px 7vw; background: var(--scrim); color: var(--on-scrim); }
.sfull-behind { position: absolute; left: 0; top: 0; right: 0; bottom: 0; }
.sfull-shown { position: relative; min-height: 0; max-width: 100%; flex: 0 1 auto; display: flex; }
.sfull-pic { display: flex; align-items: center; justify-content: center; min-height: 0; max-width: 100%; }
.sfull-pic img { border-radius: 6px; }
.sfull-cap { position: relative; flex: none; display: flex; flex-wrap: wrap; justify-content: center; gap: 14px; font-size: 13px; opacity: .85; }
.sfull-acts { display: flex; gap: 14px; }
.sfull-act { border: none; background: none; padding: 0; font: inherit; color: var(--on-scrim); cursor: pointer; }
.sfull-x { position: absolute; top: 14px; right: 18px; border: none; background: none; font-size: 22px; color: var(--on-scrim); opacity: .8; cursor: pointer; }
"#;
