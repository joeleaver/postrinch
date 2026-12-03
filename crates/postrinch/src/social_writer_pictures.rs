//! The pictures an article's body places, drawn for the rich-text editor:
//! its document names each by its tile (`attachment:tile.<n>`,
//! social_writer_body.rs), and the editor is told to show the pixels drawn
//! under that tile's name instead ([`tile_source`], installed by
//! ui/social_writer_article.rs). Each is read and drawn off the window's
//! thread as it joins or the draft opens, and let go when the editor
//! closes.

use postrinch_commands::Commands;
use postrinch_render::social::ATTACHMENT;
use postrinch_store::DraftMedia;
use rinch::image::{register_rgba, rgba_src, unregister_rgba};

use crate::off_window::off_window;
use crate::social_media_decode::{Shape, drawn};
use crate::social_writer::Writer;
use crate::social_writer_body::tile_index;

/// The largest picture file read to be drawn in the body; a larger one
/// shows as a broken picture, and its upload says whether it fits.
const LARGEST: u64 = 64 * 1024 * 1024;

/// The name tile `n`'s pixels are drawn under.
pub fn tile_name(n: u64) -> String {
    format!("postrinch-writer-tile-{n}")
}

/// What the editor shows for an image whose `src` is `src`: a tile's
/// drawn pixels for a tile's reference, else `None`, its own `src`.
pub fn tile_source(src: &str) -> Option<String> {
    let n = tile_index(src.strip_prefix(ATTACHMENT)?)?;
    Some(rgba_src(&tile_name(n)))
}

impl Writer {
    /// Draw `pictures`, by their tiles, for the editor.
    pub(crate) fn draw(self, pictures: Vec<(u64, DraftMedia)>) {
        // A post's own, being edited, come from its provider.
        let (posted, pictures): (Vec<_>, Vec<_>) = pictures
            .into_iter()
            .partition(|(_, m)| matches!(m, DraftMedia::Uploaded { .. }));
        self.fetch_posted(posted, true);
        if pictures.is_empty() {
            return;
        }
        let Some(commands) = crate::actions::commands().map(|c| (*c).clone()) else {
            return;
        };
        let session = self.session.get();
        off_window(
            "social-writer-pictures",
            move || -> Vec<u64> {
                pictures
                    .into_iter()
                    .filter(|(n, media)| draw_one(&commands, *n, media))
                    .map(|(n, _)| n)
                    .collect()
            },
            move |made: Result<Vec<u64>, String>| {
                let made = match made {
                    Ok(made) => made,
                    Err(error) => {
                        tracing::warn!(error, "the body's pictures could not be drawn");
                        return;
                    }
                };
                if self.still(session) {
                    self.drawn.update(|d| d.extend(made));
                } else {
                    for n in made {
                        let _ = unregister_rgba(&tile_name(n));
                    }
                }
            },
        );
    }

    /// Let go of every picture drawn for the editor.
    pub(crate) fn undraw(self) {
        for n in self.drawn.get() {
            // Whether it was still there tells nothing.
            let _ = unregister_rgba(&tile_name(n));
        }
        self.drawn.set(Vec::new());
    }
}

/// Draw tile `n`'s picture under its name; whether it was.
fn draw_one(commands: &Commands, n: u64, media: &DraftMedia) -> bool {
    let bytes = match media {
        DraftMedia::File { path, .. } => {
            let fits = std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() <= LARGEST);
            fits.then(|| std::fs::read(path).ok()).flatten()
        }
        DraftMedia::Kept { .. } => commands.social_kept_bytes(media).ok().flatten(),
        // Fetched apart, by `Writer::fetch_posted`.
        DraftMedia::Uploaded { .. } => None,
    };
    let Some(made) = bytes.and_then(|b| drawn(&b, Shape::Full)) else {
        return false;
    };
    let (width, height) = made.pixels.dimensions();
    match register_rgba(&tile_name(n), width, height, made.pixels.into_raw()) {
        Ok(_) => true,
        Err(error) => {
            tracing::warn!(%error, "a body's picture could not be drawn");
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tiles_reference_shows_its_drawn_pixels_and_nothing_else_is_changed() {
        assert_eq!(
            tile_source("attachment:tile.12").as_deref(),
            Some("rinch-image:postrinch-writer-tile-12")
        );
        assert_eq!(tile_source("attachment:draft.1"), None);
        assert_eq!(tile_source("https://e.example/p.png"), None);
    }
}
