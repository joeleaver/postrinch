//! Settings › About, its video part (design/mockups/ofscp-media.html,
//! "Settings › About: video"): what plays video, its licenses and the offer
//! of its source, and how to play with one's own build, as the LGPL asks.

use rinch::prelude::*;

use crate::state::State;
use crate::video_library::{Library, OWN};

/// Where the source of the library each release carries is offered: the
/// release's own page has it as `libmpv-sources.tar`.
fn source_page() -> String {
    format!(
        "https://github.com/joeleaver/postrinch/releases/tag/v{}",
        postrinch_update::CURRENT
    )
}

/// What About says of the library: what it is, then where it is.
fn said(library: &Library) -> (String, String) {
    match library {
        Library::Preparing => ("Being unpacked\u{2026}".into(), String::new()),
        Library::Ready(ready) if ready.own => (
            format!("Your own build, from {OWN}"),
            ready.path.display().to_string(),
        ),
        Library::Ready(ready) => (
            "mpv's libmpv, LGPL 2.1 or later, carried by Postrinch".into(),
            ready
                .path
                .parent()
                .map(|p| p.display().to_string())
                .unwrap_or_default(),
        ),
        Library::Missing(why) => (format!("Not available: {why}"), String::new()),
    }
}

#[component]
pub fn about_video(state: State) -> NodeHandle {
    let library = state.social.video.library;
    let shown = Memo::new(move || library.with(said));
    let licenses = Memo::new(move || library.with(|l| l.ready().and_then(|r| r.licenses.clone())));
    let hint = format!(
        "To play video with your own build of libmpv, start Postrinch with {OWN} set to its full path."
    );
    rsx! {
        div { class: "about-video",
        div { class: "facts",
            span { class: "fact-name", "Video" }
            span { {move || shown.get().0} }
            if !shown.get().1.is_empty() {
                span { class: "fact-name", "Unpacked in" }
                span { class: "mono", {move || shown.get().1} }
            }
        }
        div { class: "update-actions",
            for folder in licenses.get() {
                Button { key: folder.display().to_string(), variant: "default", size: "sm", onclick: move || open_folder(state, &folder), "Licenses" }
            }
            Button { variant: "default", size: "sm", onclick: move || open_page(state), "Source code" }
        }
        p { class: "settings-hint about-hint", {hint} }
        }
    }
}

fn open_folder(state: State, folder: &std::path::Path) {
    let attempt = state
        .error
        .start("open the video library's licenses", "About");
    attempt.ended(open::that_detached(folder));
}

fn open_page(state: State) {
    let attempt = state
        .error
        .start("open the video library's source", "About");
    attempt.ended(open::that_detached(source_page()));
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::video_library::Ready;

    #[test]
    fn about_says_which_library_plays_and_where() {
        let carried = Library::Ready(Ready {
            path: PathBuf::from("/install/video/abc/libmpv.so.2"),
            licenses: Some(PathBuf::from("/install/video/abc/licenses")),
            own: false,
        });
        let (what, at) = said(&carried);
        assert!(what.contains("LGPL"), "{what}");
        assert_eq!(PathBuf::from(at), PathBuf::from("/install/video/abc"));
        let own = Library::Ready(Ready {
            path: PathBuf::from("/opt/mpv/libmpv.so.2"),
            licenses: None,
            own: true,
        });
        assert!(said(&own).0.contains(OWN));
        let missing = said(&Library::Missing("no library".into())).0;
        assert_eq!(missing, "Not available: no library");
        assert!(source_page().ends_with(&format!("/v{}", postrinch_update::CURRENT)));
    }
}
