//! The files of a published post being edited, shown in the editor
//! (social_writer_edit.rs): they are up already, so their bytes come from
//! the cache or their provider, as the reader's do (social_media_fetch.rs),
//! and are what their message says they are only once read and checked.
//! A picture its body places is drawn under its tile's name, as a picture
//! added is (social_writer_pictures.rs); the cover and a picture after the
//! text get their tile's thumbnail and size.

use postrinch_ofscp::ofscp_core::wire::Attachment;
use postrinch_store::DraftMedia;
use rinch::image::{register_rgba, unregister_rgba};

use crate::social_accounts::on_engine;
use crate::social_compose::TrayItem;
use crate::social_compose_join::drawn as thumbnail;
use crate::social_media::{Kind, Media, posted};
use crate::social_media_decode::{Shape, drawn};
use crate::social_media_fetch::{SHOWN, read};
use crate::social_writer::Writer;
use crate::social_writer_pictures::tile_name;

/// What came of reading one: whether its tile was drawn for the body, and
/// its size and thumbnail for its tile.
type Fetched = (bool, Option<u64>, Option<std::sync::Arc<str>>);

impl Writer {
    /// Show `files`, those of the post being edited by their tiles: drawn
    /// for the body where `placed`, else with a thumbnail on their tiles.
    pub(crate) fn fetch_posted(self, files: Vec<(u64, DraftMedia)>, placed: bool) {
        let Some(edit) = self.editing.get() else {
            return;
        };
        let session = self.session.get();
        for (n, media) in files {
            let Some(shown) = media_of(&edit.message, &media) else {
                continue;
            };
            let mime = media.mime();
            on_engine(
                move |social| async move {
                    let bytes = read(&social, &shown, SHOWN, &|_| {}).await.ok()?;
                    let made = tokio::task::spawn_blocking(move || -> Fetched {
                        let size = Some(bytes.len() as u64);
                        if !placed {
                            return (false, size, thumbnail(&mime, &bytes));
                        }
                        let drew = drawn(&bytes, Shape::Full).is_some_and(|made| {
                            let (width, height) = made.pixels.dimensions();
                            let pixels = made.pixels.into_raw();
                            register_rgba(&tile_name(n), width, height, pixels).is_ok()
                        });
                        (drew, size, None)
                    });
                    made.await.ok()
                },
                move |answer: Result<Option<Fetched>, String>| match answer {
                    Ok(Some(fetched)) => self.fetched(session, n, fetched),
                    Ok(None) => {}
                    Err(error) => tracing::warn!(error, "a post's file could not be shown"),
                },
            );
        }
    }

    /// Tile `n`'s file was read for the opening `session`.
    fn fetched(self, session: u64, n: u64, (drew, size, thumb): Fetched) {
        if !self.still(session) {
            if drew {
                let _ = unregister_rgba(&tile_name(n));
            }
            return;
        }
        if drew {
            self.drawn.update(|d| d.push(n));
            return;
        }
        let fill = |item: &mut TrayItem| {
            if item.n == n {
                item.size = size.or(item.size);
                item.thumb = thumb.clone().or(item.thumb.take());
            }
        };
        self.cover.update(|c| c.iter_mut().for_each(fill));
        self.files.update(|f| f.iter_mut().for_each(fill));
    }
}

/// `media`, a picture `message` carries, as the reader fetches it; `None`
/// for what is not up already, or not a picture.
fn media_of(message: &postrinch_store::SocialMessage, media: &DraftMedia) -> Option<Media> {
    let DraftMedia::Uploaded { attachment } = media else {
        return None;
    };
    let attachment: Attachment = serde_json::from_value(attachment.clone()).ok()?;
    posted(message, &attachment).filter(|m| m.kind == Kind::Picture)
}
