//! The pictures and files under a message, after the Social mockup: the
//! pictures large, two to a row when there are more than one, each in a
//! box that has its size before its picture is here, so that nothing moves
//! when it comes; then a card for each other file, with its name, its
//! size, Save… and Open.

use postrinch_commands::size_text;
use rinch::Effect;
use rinch::prelude::*;

use crate::social_files::FileState;
use crate::social_lightbox::Lightbox;
use crate::social_media::{Kind, Media};
use crate::social_media_decode::Shape;
use crate::social_media_fetch::Trouble;
use crate::social_pictures::{Pic, pic_key};
use crate::social_video::Spot;
use crate::state::State;

/// The most boxes of pictures under a message.
const BOXES: usize = 4;

/// How long a picture loads before its box says so, in milliseconds.
const SLOW: u32 = 400;

/// What `media` shows as under its message; `None` for none. `full` shows
/// a picture of it full size. `in_thread` when the message is in a
/// thread's panel: a video plays in the box clicked, not in the stream's.
#[component]
pub fn social_media(
    state: State,
    media: Vec<Media>,
    full: std::rc::Rc<dyn Fn(&Media)>,
    in_thread: bool,
) -> NodeHandle {
    let (pictures, files): (Vec<Media>, Vec<Media>) =
        media.into_iter().partition(|m| m.kind == Kind::Picture);
    let (class, shape) = if pictures.len() > 1 {
        ("smedia two", Shape::Pair)
    } else {
        ("smedia", Shape::Single)
    };
    let grid = (!pictures.is_empty()).then(|| {
        // Full size steps through those the last box only counts.
        let over = pictures.len().saturating_sub(BOXES);
        let boxes: Vec<NodeHandle> = pictures
            .into_iter()
            .take(BOXES)
            .enumerate()
            .map(|(i, m)| {
                let more = if i + 1 == BOXES { over } else { 0 };
                picture(__scope, state, m, shape, more, full.clone())
            })
            .collect();
        rsx! { div { class: class, {boxes} } }
    });
    let cards: Vec<NodeHandle> = files
        .into_iter()
        .map(|m| match (m.kind, Spot::of(&m, in_thread)) {
            (Kind::Video, Some(spot)) => video(__scope, state, m, spot),
            _ => file(__scope, state, m),
        })
        .collect();
    rsx! { div { {grid} {cards} } }
}

/// A picture in its box: a click shows it full size. What it waits for, or
/// why it is not shown, is said in the box, which keeps its size.
#[component]
pub fn picture(
    state: State,
    media: Media,
    shape: Shape,
    more: usize,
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
    let loading = Memo::new(move || pic.get() == Some(Pic::Loading));
    // What loads at once does not say that it loads. Each time it starts
    // loading is timed apart: a timer of a load that ended says nothing of
    // the next.
    let slow = Signal::new(false);
    let started = std::rc::Rc::new(std::cell::Cell::new(0u64));
    Effect::new(move || {
        slow.set(false);
        let this = started.get() + 1;
        started.set(this);
        if loading.get() {
            let started = started.clone();
            set_timeout(SLOW, move || {
                if started.get() == this {
                    slow.set(true);
                }
            });
        }
    });
    let (label, name, line) = (media.line(), media.name.clone(), media.line());
    let (clicked, shown, about, going) =
        (media.clone(), media.clone(), media.clone(), media.clone());
    // Over whatever the box says: the rest are behind it.
    let more = (more > 0).then(|| {
        let (full, media) = (full.clone(), media.clone());
        rsx! { button { class: "spic-more", onclick: move || full(&media), {format!("+{more}")} } }
    });
    let node = rsx! {
        div { class: "spic",
            for (src, small) in ready.get() {
                button { key: src.clone(), class: "spic-open", title: label.clone(), onclick: {
                        let (full, media) = (full.clone(), clicked.clone());
                        move || full(&media)
                    },
                    img { class: if small { "spic-img small" } else { "spic-img" }, src: src.clone(), alt: name.clone() }
                    {sending(__scope, state, &going)}
                }
            }
            for trouble in trouble.get() {
                div { key: format!("{trouble:?}"), class: "spic-not", {not_shown(__scope, state, about.clone(), trouble)} }
            }
            if loading.get() && slow.get() {
                div { class: "spic-not", {format!("Loading {line}")} }
            }
            {more}
        }
    };
    state.social.pictures.shows(shown, shape, node.clone());
    node
}

/// A video a provider has, at `spot`: in its box with its card under it
/// when the library to play it is here, else its card alone.
#[component]
fn video(state: State, media: Media, spot: Spot) -> NodeHandle {
    let library = state.social.video.library;
    let plays = Memo::new(move || library.with(|l| l.ready().is_some()));
    let (boxed, card) = (media.clone(), media);
    rsx! {
        div {
            if plays.get() {
                {crate::ui::social_video::video_box(__scope, state, boxed.clone(), spot.clone())}
            }
            {file(__scope, state, card.clone())}
        }
    }
}

/// Why `media`'s box has no picture, and what can be done about it: one
/// that cannot be drawn is a file like another.
#[component]
fn not_shown(state: State, media: Media, trouble: Trouble) -> NodeHandle {
    let name = media.name.clone();
    match trouble {
        Trouble::Bad | Trouble::TooLarge => file(__scope, state, media),
        Trouble::Unreachable => rsx! { div { div { b { {name} } } "Loads when you are online" } },
        Trouble::Gone => rsx! { div { div { b { {name} } } "No longer available" } },
        Trouble::Failed => rsx! {
            div {
                div { class: "spic-failed", {said(&media, trouble)} }
                button { class: "social-btn", onclick: move || state.social.pictures.again(&media), "Try again" }
            }
        },
    }
}

/// How far `media` is up, along the foot of its box.
#[component]
fn sending(state: State, media: &Media) -> Option<NodeHandle> {
    if media.posted().is_some() {
        return None;
    }
    let at = up(state, media.key.clone());
    let percent = Memo::new(move || at.get().map(percent));
    Some(rsx! {
        div { class: "spic-up", style: {move || if percent.get().is_some() { "" } else { "display: none" }},
            div { class: "spic-up-said", {move || format!("Uploading {}%", percent.get().unwrap_or(0))} }
            div { class: "spic-up-bar", div { class: "spic-up-fill", style: {move || format!("width: {}%", percent.get().unwrap_or(0))} } }
        }
    })
}

/// How many bytes of the file `key` names are up, and of how many, while it
/// goes.
fn up(state: State, key: String) -> Memo<Option<(u64, u64)>> {
    let sending = state.social.sending;
    Memo::new(move || sending.with(|s| s.get(&key).copied()))
}

fn percent((here, of): (u64, u64)) -> u64 {
    here.min(of) * 100 / of.max(1)
}

/// What is said full size in place of a picture.
pub fn said(media: &Media, trouble: Trouble) -> String {
    let name = &media.name;
    match trouble {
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
    let failed =
        Memo::new(move || matches!(stands.get(), Some(FileState::Not(t)) if t != Trouble::Gone));
    let sent = up(state, media.key.clone());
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
                div { class: {|| if failed.get() { "sfile-line trouble" } else { "sfile-line" }}, {move || match sent.get() {
                    Some((at, of)) => format!("Uploading {} of {}", size_text(at.min(of)), size_text(of)),
                    None => stood(&line, stands.get()),
                }} }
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
            div { class: "sfile-fill", style: {|| match sent.get() {
                Some(at) => format!("width: {}%", percent(at)),
                None => width(&filled, stands.get()),
            }} }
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
        (Some(FileState::Downloading(here)), Some(of)) if of > 0 => percent((here, of)),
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
.spic { display: flex; align-items: center; justify-content: center; position: relative; width: 100%; height: 220px; padding: 0; border: none; border-radius: 8px; overflow: hidden; background: var(--hover); color: var(--muted); font-size: 12.5px; }
.spic-open { display: flex; align-items: center; justify-content: center; width: 100%; height: 100%; padding: 0; border: none; background: none; cursor: zoom-in; }
.spic-more { position: absolute; left: 0; top: 0; right: 0; bottom: 0; width: 100%; padding: 0; border: none; cursor: zoom-in; display: flex; align-items: center; justify-content: center; font: inherit; font-size: 24px; font-weight: 600; background: var(--scrim); color: var(--on-scrim); opacity: .8; }
.spic-failed { margin-bottom: 8px; font-weight: 600; color: var(--trouble); }
.spic-up { position: absolute; left: 0; right: 0; bottom: 0; padding: 4px 10px 10px; background: var(--scrim); color: var(--on-scrim); font-size: 12px; text-align: left; }
.spic-up-bar { height: 4px; margin-top: 4px; border-radius: 2px; background: var(--muted); }
.spic-up-fill { height: 4px; border-radius: 2px; background: var(--on-scrim); }
.smedia.two .spic { height: 160px; }
.spic-img { display: block; width: 100%; height: 100%; object-fit: cover; }
.spic-img.small { object-fit: none; }
.spic-not { display: block; padding: 0 12px; text-align: center; overflow-wrap: anywhere; }
.sfile { display: flex; align-items: center; gap: 10px; position: relative; overflow: hidden; width: fit-content; max-width: 100%; margin-top: 6px; padding: 6px 10px; border: 1px solid var(--line); border-radius: 8px; background: var(--surface); font-size: 13px; }
.sfile-mark { width: 28px; height: 28px; flex: none; display: flex; align-items: center; justify-content: center; border-radius: 6px; background: var(--accent-tint); color: var(--accent-ink); font-size: 10px; font-weight: 700; }
.sfile-text { min-width: 0; }
.sfile-name { color: var(--ink); text-align: left; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.sfile-line { text-align: left; color: var(--muted); font-size: 12px; }
.sfile-line.trouble { color: var(--trouble); }
.sfile-fill { position: absolute; left: 0; bottom: 0; height: 3px; background: var(--accent); }
"#;

#[cfg(test)]
#[path = "social_media_tests.rs"]
mod tests;
