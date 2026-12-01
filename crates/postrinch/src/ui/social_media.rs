//! The pictures and files under a message, after the Social mockup: the
//! pictures large, two to a row when there are more than one, each in a
//! box that has its size before its picture is here, so that nothing moves
//! when it comes; then a card for each other file, with its name, its
//! size, Save… and Open.

use postrinch_commands::size_text;
use rinch::prelude::*;

use crate::social_files::FileState;
use crate::social_lightbox::Lightbox;
use crate::social_media::{Kind, Media};
use crate::social_media_decode::Shape;
use crate::social_media_fetch::Trouble;
use crate::social_pictures::{Pic, pic_key};
use crate::state::State;

/// What `media` shows as under its message; `None` for none. `full` shows
/// a picture of it full size.
#[component]
pub fn social_media(
    state: State,
    media: Vec<Media>,
    full: std::rc::Rc<dyn Fn(&Media)>,
) -> NodeHandle {
    let (pictures, files): (Vec<Media>, Vec<Media>) =
        media.into_iter().partition(|m| m.kind == Kind::Picture);
    let (class, shape) = if pictures.len() > 1 {
        ("smedia two", Shape::Pair)
    } else {
        ("smedia", Shape::Single)
    };
    let grid = (!pictures.is_empty()).then(|| {
        let boxes: Vec<NodeHandle> = pictures
            .into_iter()
            .map(|m| picture(__scope, state, m, shape, full.clone()))
            .collect();
        rsx! { div { class: class, {boxes} } }
    });
    let cards: Vec<NodeHandle> = files.into_iter().map(|m| file(__scope, state, m)).collect();
    rsx! { div { {grid} {cards} } }
}

/// A picture in its box: a click shows it full size, which also loads one
/// that waits to be asked for.
#[component]
fn picture(
    state: State,
    media: Media,
    shape: Shape,
    full: std::rc::Rc<dyn Fn(&Media)>,
) -> NodeHandle {
    let key = pic_key(&media, shape);
    let pic = Memo::new(move || state.social.pictures.pics.with(|p| p.get(&key).cloned()));
    let ready = Memo::new(move || match pic.get() {
        Some(Pic::Ready { src, small, .. }) => Some((src, small)),
        _ => None,
    });
    let trouble = Memo::new(move || match pic.get() {
        Some(Pic::Not(trouble)) => Some(trouble),
        _ => None,
    });
    let (label, name) = (media.line(), media.name.clone());
    let (clicked, shown, about) = (media.clone(), media.clone(), media);
    let node = rsx! {
        button { class: "spic", title: label, onclick: move || full(&clicked),
            for (src, small) in ready.get() {
                img { key: src.clone(), class: if small { "spic-img small" } else { "spic-img" }, src: src.clone(), alt: name.clone() }
            }
            for trouble in trouble.get() {
                span { key: format!("{trouble:?}"), class: "spic-not", {said(&about, trouble)} }
            }
        }
    };
    state.social.pictures.shows(shown, shape, node.clone());
    node
}

/// What a box says in place of its picture.
pub fn said(media: &Media, trouble: Trouble) -> String {
    let name = &media.name;
    match trouble {
        Trouble::Held | Trouble::Large => media.line(),
        Trouble::Unreachable => format!("{name}: loads when you are online"),
        Trouble::Gone => format!("{name} is no longer available"),
        Trouble::Bad => format!("{name} isn't a picture Postrinch can show"),
        Trouble::TooLarge => format!("{name} is too large for Postrinch to show"),
        Trouble::Failed => format!("Couldn't load {name}"),
    }
}

/// A file's card.
#[component]
fn file(state: State, media: Media) -> NodeHandle {
    let key = media.key.clone();
    let stands = Memo::new(move || state.social.files.states.with(|s| s.get(&key).cloned()));
    let downloading = Memo::new(move || matches!(stands.get(), Some(FileState::Downloading(_))));
    let gone = Memo::new(move || stands.get() == Some(FileState::Not(Trouble::Gone)));
    // What is still to be uploaded is the person's own file.
    let posted = media.posted().is_some();
    let offers = Memo::new(move || posted && !downloading.get() && !gone.get());
    let opens = posted && matches!(media.kind, Kind::File | Kind::Video);
    let (line, filled) = (media.clone(), media.clone());
    let (save, open) = (media.clone(), media.clone());
    let (mark, name, title) = (media.mark(), media.name.clone(), media.name.clone());
    rsx! {
        div { class: "sfile",
            span { class: "sfile-mark", {mark} }
            div { class: "sfile-text",
                div { class: "sfile-name", title: title, {name} }
                div { class: "sfile-line", {move || stood(&line, stands.get())} }
            }
            if offers.get() {
                button { class: "social-btn", onclick: {
                    let media = save.clone();
                    move || state.save_social_file(&media)
                }, "Save\u{2026}" }
            }
            if opens && offers.get() {
                button { class: "social-btn", onclick: {
                    let media = open.clone();
                    move || state.open_social_file(&media)
                }, "Open" }
            }
            div { class: "sfile-fill", style: {|| width(&filled, stands.get())} }
        }
    }
}

/// How `media`'s card says it stands.
fn stood(media: &Media, stands: Option<FileState>) -> String {
    match (stands, media.size) {
        (None, _) => media.about(),
        (Some(FileState::Downloading(here)), Some(of)) => {
            format!(
                "Downloading {} of {}",
                size_text(here.min(of)),
                size_text(of)
            )
        }
        (Some(FileState::Downloading(here)), None) => format!("Downloading {}", size_text(here)),
        (Some(FileState::Not(Trouble::Gone)), _) => "No longer available".into(),
        (Some(FileState::Not(_)), _) => "Couldn't download".into(),
    }
}

/// The line along a card's foot: how much of `media` is here.
fn width(media: &Media, stands: Option<FileState>) -> String {
    let percent = match (stands, media.size) {
        (Some(FileState::Downloading(here)), Some(of)) if of > 0 => here.min(of) * 100 / of,
        _ => 0,
    };
    format!("width: {percent}%")
}

/// `media` full size, when it is a picture of `all`.
pub fn show_full(state: State, all: &[Media], media: &Media, caption: String) {
    if let Some(shown) = Lightbox::at(all, &media.key, caption) {
        state.show_full(shown);
    }
}

pub const CSS: &str = r#"
.smedia { display: grid; gap: 4px; margin-top: 6px; max-width: 460px; }
.smedia.two { grid-template-columns: 1fr 1fr; }
.spic { display: flex; align-items: center; justify-content: center; position: relative; width: 100%; height: 220px; padding: 0; border: none; border-radius: 8px; overflow: hidden; background: var(--hover); color: var(--muted); font: inherit; font-size: 12.5px; cursor: zoom-in; }
.smedia.two .spic { height: 160px; }
.spic-img { display: block; width: 100%; height: 100%; object-fit: cover; }
.spic-img.small { object-fit: none; }
.spic-not { display: block; padding: 0 12px; text-align: center; overflow-wrap: anywhere; }
.sfile { display: flex; align-items: center; gap: 10px; position: relative; overflow: hidden; width: fit-content; max-width: 100%; margin-top: 6px; padding: 6px 10px; border: 1px solid var(--line); border-radius: 8px; background: var(--surface); font-size: 13px; }
.sfile-mark { width: 28px; height: 28px; flex: none; display: flex; align-items: center; justify-content: center; border-radius: 6px; background: var(--accent-tint); color: var(--accent-ink); font-size: 10px; font-weight: 700; }
.sfile-text { min-width: 0; }
.sfile-name { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.sfile-line { color: var(--muted); font-size: 12px; }
.sfile-fill { position: absolute; left: 0; bottom: 0; height: 3px; background: var(--accent); }
"#;

#[cfg(test)]
#[path = "social_media_tests.rs"]
mod tests;
