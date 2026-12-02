//! A video under its message, after the Social mockup and the states in
//! ofscp-media.html: a box with its poster, ▶ and its length, which plays
//! it in place when clicked; under it, the file's card, to save it or open
//! it in the person's own player.

use rinch::core::reactive::on_cleanup;
use rinch::prelude::*;

use postrinch_commands::size_text;

use crate::social_media::Media;
use crate::social_media_decode::Shape;
use crate::social_pictures::{Pic, pic_key};
use crate::social_video::{Spot, Stage, VideoUi};
use crate::state::State;

/// `media`, a video a provider has, in its box: in a thread's panel when
/// `in_thread`, else in a stream.
#[component]
pub fn video_box(state: State, media: Media, in_thread: bool) -> NodeHandle {
    let video = state.social.video;
    let spot = Spot {
        key: media.key.clone(),
        in_thread,
    };
    let watched = spot.clone();
    let stage = Memo::new(move || video.stage(&watched));
    let poster = poster(__scope, state, &media);
    let length = media
        .posted()
        .and_then(|p| p.media.duration_ms)
        .map(length_text);
    let (playing, troubled) = (media.clone(), media.clone());
    let (play_spot, again_spot, player_spot) = (spot.clone(), spot.clone(), spot.clone());
    let size = media.size;
    let title = format!("Play {}", media.name);
    // Its player goes with the box, unless the box is drawn again in its
    // place: none plays out of sight, and none is made without a click.
    video.drawn(spot.clone());
    on_cleanup(move || video.gone(spot));
    let node = rsx! {
        div { class: "svid",
            {poster}
            if stage.get().is_none() {
                button { class: "svid-start", title: title.clone(), onclick: {
                        let (media, spot) = (playing.clone(), play_spot.clone());
                        move || state.play_video(&media, spot.clone())
                    },
                    span { class: "svid-play", "\u{25b6}" }
                    for length in length.clone() {
                        div { key: length.clone(), class: "svid-bar", span { "0:00" } i {} span { {length.clone()} } }
                    }
                }
            }
            if matches!(stage.get(), Some(Stage::Downloading(_))) {
                div { class: "spic-up",
                    div { class: "spic-up-said", {move || downloading(size, stage.get())} }
                    div { class: "spic-up-bar", div { class: "spic-up-fill", style: {move || format!("width: {}%", percent(size, stage.get()))} } }
                }
            }
            for file in playing_file(stage.get()) {
                div { key: file.clone(), class: "svid-in",
                    {player(__scope, video, &player_spot, file.clone())}
                }
            }
            for why in trouble(stage.get()) {
                div { key: why.clone(), class: "svid-not",
                    b { {format!("Couldn't play {}", troubled.name)} }
                    span { {why.clone()} }
                    button { class: "social-btn", onclick: {
                            let (media, spot) = (troubled.clone(), again_spot.clone());
                            move || state.play_video(&media, spot.clone())
                        }, "Try again" }
                }
            }
        }
    };
    node
}

/// The player of the attempt playing at `spot`, starting where an earlier
/// player of it was.
fn player(__scope: &mut RenderScope, video: VideoUi, spot: &Spot, file: String) -> NodeHandle {
    let attempt = video.attempt(spot).unwrap_or_default();
    crate::video_player::player(
        __scope,
        file,
        video.resume(attempt),
        video.heard(attempt),
        video.failed(attempt),
    )
}

/// The poster, drawn the way a picture is, once it is near the screen.
fn poster(__scope: &mut RenderScope, state: State, media: &Media) -> Option<NodeHandle> {
    let poster = media.poster.as_deref()?.clone();
    let key = pic_key(&poster, Shape::Single);
    let src = Memo::new(move || {
        state.social.pictures.pics.with(|p| match p.get(&key) {
            Some(Pic::Ready { src, .. }) => Some(src.clone()),
            _ => None,
        })
    });
    let node = rsx! {
        div { class: "svid-poster",
            for src in src.get() {
                img { key: src.clone(), class: "spic-img", src: src.clone(), alt: "" }
            }
        }
    };
    state
        .social
        .pictures
        .shows(poster, Shape::Single, node.clone());
    Some(node)
}

fn playing_file(stage: Option<Stage>) -> Option<String> {
    match stage {
        Some(Stage::Playing(file)) => Some(file),
        _ => None,
    }
}

fn trouble(stage: Option<Stage>) -> Option<String> {
    match stage {
        Some(Stage::Not(why)) => Some(why),
        _ => None,
    }
}

/// What a box downloading a video of `size` bytes says.
fn downloading(size: Option<u64>, stage: Option<Stage>) -> String {
    let here = match stage {
        Some(Stage::Downloading(here)) => here,
        _ => 0,
    };
    match size {
        Some(of) => format!(
            "Downloading {} of {}",
            size_text(here.min(of)),
            size_text(of)
        ),
        None => format!("Downloading {}", size_text(here)),
    }
}

fn percent(size: Option<u64>, stage: Option<Stage>) -> u64 {
    match (stage, size) {
        (Some(Stage::Downloading(here)), Some(of)) if of > 0 => here.min(of) * 100 / of,
        _ => 0,
    }
}

/// A length as a player shows it: "1:42", "1:02:03".
pub fn length_text(ms: u64) -> String {
    let s = ms / 1000;
    let (h, m, s) = (s / 3600, s / 60 % 60, s % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

pub const CSS: &str = r#"
.svid { position: relative; display: flex; align-items: center; justify-content: center; width: 100%; max-width: 420px; height: 230px; margin-top: 6px; border-radius: 8px; overflow: hidden; background: linear-gradient(135deg, var(--video-bg), var(--video-bg-2)); color: var(--on-scrim); font-size: 12.5px; }
.svid-poster { position: absolute; left: 0; top: 0; right: 0; bottom: 0; }
.svid-start { position: absolute; left: 0; top: 0; right: 0; bottom: 0; width: 100%; height: 100%; padding: 0; border: none; background: none; color: inherit; cursor: pointer; display: flex; align-items: center; justify-content: center; font: inherit; }
.svid-play { width: 54px; height: 54px; border-radius: 50%; background: var(--scrim); display: flex; align-items: center; justify-content: center; font-size: 22px; }
.svid-start:hover .svid-play { background: var(--accent); }
.svid-bar { position: absolute; left: 10px; right: 10px; bottom: 8px; display: flex; gap: 8px; align-items: center; font-size: 11.5px; text-shadow: 0 1px 2px #000; }
.svid-bar i { flex: 1; height: 3px; border-radius: 2px; background: var(--on-scrim); opacity: .3; }
.svid-in { position: absolute; left: 0; top: 0; right: 0; bottom: 0; }
.svid-player { display: flex; flex-direction: column; width: 100%; height: 100%; background: #000; }
.svid-not { position: absolute; left: 0; top: 0; right: 0; bottom: 0; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 8px; padding: 12px; text-align: center; overflow-wrap: anywhere; background: var(--hover); color: var(--muted); }
.svid-not b { color: var(--trouble); font-weight: 600; }
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_length_reads_as_a_player_shows_it() {
        assert_eq!(length_text(0), "0:00");
        assert_eq!(length_text(102_400), "1:42");
        assert_eq!(length_text(3_723_000), "1:02:03");
    }
}
