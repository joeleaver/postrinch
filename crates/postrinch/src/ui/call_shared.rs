//! A shared screen on the call's stage, after the calls mockup's "Screen
//! share": the screen fills the stage, its picture whole, tagged at the
//! right "<Name>'s screen" ("Your screen" for one's own), and dark until
//! its track arrives. Its sharer's own tile leads the strip below
//! (`call_stage.rs`).

use rinch::prelude::*;

use crate::call_stage::Shared;
use crate::ui::call_screen::Screen;
use crate::ui::call_tile::camera;

#[component]
pub fn call_shared(screen: Screen) -> NodeHandle {
    let shared =
        Memo::new(move || screen.with_stage(|s| s.as_ref().and_then(|s| s.shared.clone())));
    let video = Memo::new(move || shared.get().and_then(|s| s.video));
    let tag = Memo::new(move || shared.get().map(|s| tag(screen, &s)).unwrap_or_default());
    rsx! {
        div { class: "ctile video cshared",
            for shown in video.get() {
                div { key: shown.id.clone(), class: "ctile-cam cshared-picture", {camera(__scope, &shown)} }
            }
            if video.get().is_none() {
                div { class: "ctile-dark" }
            }
            span { class: "ctile-tag cshared-tag", {move || tag.get()} }
        }
    }
}

/// Whose screen it is, as its tag says.
fn tag(screen: Screen, shared: &Shared) -> String {
    if shared.me {
        return "Your screen".to_owned();
    }
    let name = screen
        .state
        .person_name(&screen.account.get(), &shared.user);
    format!("{name}\u{2019}s screen")
}

pub const CSS: &str = r#"
.cshared { background: #000; }
.cshared-tag { left: auto; right: 8px; }
"#;
