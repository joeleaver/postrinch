//! The tray above a composer's text, after the authoring mockup: a tile
//! for each picture (drawn), video or file waiting to go, its name and
//! size along its foot and ✕ in its corner. ✕ gives the text its focus
//! back, so that Ctrl+V pastes the next file at once. The article and
//! memo editor shows its files in the same tiles.

use rinch::prelude::*;

use crate::social_compose::{Composer, TrayItem, TrayKind};
use crate::social_said::sentence;
use crate::social_upload_heard::TileUpload;

#[component]
pub fn social_tray(composer: Composer, text: NodeHandle) -> NodeHandle {
    rsx! {
        div { class: "stray",
            style: {move || if composer.tray.with(Vec::is_empty) { "display: none" } else { "" }},
            for item in composer.tray.get() {
                div { key: item.n.to_string(), {tile(__scope, composer, item.clone(), text.clone())} }
            }
        }
    }
}

/// A composer's tile: ✕ takes the file out and gives the text its focus.
fn tile(
    __scope: &mut RenderScope,
    composer: Composer,
    item: TrayItem,
    text: NodeHandle,
) -> NodeHandle {
    let media = item.media.clone();
    let upload = Memo::new(move || composer.tile_upload(&media));
    let n = item.n;
    let item = row(composer.tray, item);
    tray_tile(__scope, item, upload, move || {
        composer.remove(n);
        // The button pressed goes with its tile, and the focus with it.
        if let Some(area) = text.query_selector("textarea") {
            area.focus();
        }
    })
}

/// The tile `item` is in `items` as it is now: what is looked at after it
/// is shown (a reopened draft's sizes and pictures) shows in the tile its
/// key keeps. `item` stands in for it once it is taken out, until its
/// tile, keyed, goes with it, and what `item` holds with it
/// (`a_tile_taken_out_lets_go_of_its_picture`).
pub fn row(items: Signal<Vec<TrayItem>>, item: TrayItem) -> Memo<TrayItem> {
    let n = item.n;
    Memo::new(move || {
        items
            .with(|all| all.iter().find(|i| i.n == n).cloned())
            .unwrap_or_else(|| item.clone())
    })
}

/// A tile for `item`, its upload as `upload` says, ✕ doing `remove`: a
/// composer's, and the article and memo editor's.
pub fn tray_tile(
    __scope: &mut RenderScope,
    item: Memo<TrayItem>,
    upload: Memo<TileUpload>,
    remove: impl Fn() + 'static,
) -> NodeHandle {
    let class = match rinch::untracked(|| item.get().kind) {
        TrayKind::Picture => "satt pic",
        TrayKind::Video => "satt vid",
        TrayKind::File => "satt doc",
    };
    let thumb = Memo::new(move || item.get().thumb);
    let label = Memo::new(move || item.get().label());
    let failed = move || match upload.get() {
        TileUpload::Failed(error) => Some(error),
        _ => None,
    };
    let going = move || match upload.get() {
        TileUpload::Going(percent) => Some(percent),
        _ => None,
    };
    rsx! {
        div { class: {move || if failed().is_some() { format!("{class} failed") } else { class.to_owned() }},
            title: {move || match failed() {
                Some(error) => format!("{}\nNot uploaded. {}", label.get(), sentence(&error)),
                None => label.get(),
            }},
            if let Some(src) = thumb.get() {
                img { class: "satt-img", src: src.to_string(), alt: "" }
            }
            button { class: "satt-rm", title: "Take it out", onclick: remove, "\u{2715}" }
            span { class: "satt-lbl",
                {move || if failed().is_some() { format!("Not uploaded \u{b7} {}", label.get()) } else { label.get() }}
            }
            div { class: "satt-prog",
                style: {move || if going().is_some() { "" } else { "display: none" }},
                div { class: "satt-done", style: {move || format!("width: {}%", going().unwrap_or(0))} }
            }
        }
    }
}

#[cfg(test)]
#[path = "social_tray_tests.rs"]
mod tests;

pub const CSS: &str = r#"
.stray { display: flex; gap: 8px; padding-bottom: 8px; border-bottom: 1px solid var(--line-soft); margin-bottom: 6px; flex-wrap: wrap; }
.satt { width: 120px; height: 84px; border-radius: 8px; position: relative; overflow: hidden; border: 1px solid var(--line); background: var(--hover); }
.satt.vid { background: linear-gradient(135deg, #1b1f2a, #34405a); }
.satt-img { position: absolute; left: 0; top: 0; width: 100%; height: 100%; object-fit: cover; }
.satt-rm { position: absolute; top: 4px; right: 4px; width: 20px; height: 20px; padding: 0; border: none; border-radius: 50%; background: rgba(0,0,0,.55); color: #fff; font-size: 11px; display: flex; align-items: center; justify-content: center; cursor: pointer; }
.satt-lbl { position: absolute; left: 0; right: 0; bottom: 0; font-size: 11px; padding: 3px 6px; background: rgba(0,0,0,.5); color: #fff; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
.satt.doc .satt-lbl { background: none; color: var(--ink-2); }
.satt.failed { border-color: var(--trouble); }
.satt.failed .satt-lbl { background: var(--trouble); color: var(--surface); }
.satt-prog { position: absolute; left: 6px; right: 6px; top: 38px; height: 4px; background: rgba(255,255,255,.25); border-radius: 2px; }
.satt-done { height: 100%; background: #fff; border-radius: 2px; }
.satt.pic .satt-prog { background: rgba(0,0,0,.35); }
.satt.doc .satt-prog { background: var(--line); }
.satt.doc .satt-done { background: var(--accent); }
"#;
