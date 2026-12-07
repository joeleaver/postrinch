//! Each social account's own picture, as Settings and the profile dialog
//! show it (design/mockups/ofscp-authoring.html, "Profile and avatar"):
//! the one chosen here while it is on its way, else the one its profile
//! names, read through the engine's media cache (docs/ofscp.md, "Media").
//!
//! A picture is read again only when where it comes from changes, so a
//! reload of the accounts list costs nothing for an account whose picture
//! stayed the same.

use std::collections::HashMap;

use postrinch_commands::SocialAvatar;
use postrinch_ofscp::ofscp_core::Actor;
use postrinch_ofscp::ofscp_core::wire::Attachment;
use postrinch_social::{MediaRef, Social};
use postrinch_store::DraftMedia;
use rinch::prelude::*;

use crate::social_accounts::{SocialAccountsUi, on_engine};
use crate::social_faces::FacesUi;
use crate::social_profile::data_url;

/// The type a picture is shown as when nothing says what it is.
const PICTURE: &str = "image/png";

/// Where an account's picture comes from: what it is read from, and the
/// key that says whether that changed.
#[derive(Debug, Clone, PartialEq)]
pub enum Source {
    /// The profile's, at its provider.
    Profile { url: String },
    /// Chosen here, kept on this computer.
    Kept { blob: String, mime: Option<String> },
    /// Chosen here, a file on this computer.
    File {
        path: std::path::PathBuf,
        mime: Option<String>,
    },
    /// Chosen here and uploaded, the profile not changed yet.
    Uploaded { attachment: serde_json::Value },
}

impl Source {
    /// Where `avatar` comes from; `None` when the account has no picture.
    pub fn of(avatar: &SocialAvatar) -> Option<Source> {
        Some(match avatar {
            SocialAvatar::None => return None,
            SocialAvatar::Url { url } => Source::Profile { url: url.clone() },
            SocialAvatar::Pending { media } => match media {
                DraftMedia::Kept { blob, mime, .. } => Source::Kept {
                    blob: blob.clone(),
                    mime: mime.clone(),
                },
                DraftMedia::File { path, mime } => Source::File {
                    path: path.clone(),
                    mime: mime.clone(),
                },
                DraftMedia::Uploaded { attachment } => Source::Uploaded {
                    attachment: attachment.clone(),
                },
            },
        })
    }

    /// The picture's bytes and type, read by the engine.
    async fn read(self, social: Social, actor: String) -> Result<(String, Vec<u8>), String> {
        match self {
            Source::Profile { .. } => {
                let fetched = social
                    .fetch_avatar(&actor, &actor)
                    .await
                    .map_err(|e| e.to_string())?
                    .ok_or("the profile names no picture")?;
                let mime = fetched.media.mime.unwrap_or_else(|| PICTURE.into());
                Ok((mime, fetched.bytes))
            }
            Source::Kept { blob, mime } => {
                let store = social.store().clone();
                let bytes = tokio::task::spawn_blocking(move || store.social_kept_bytes(&blob))
                    .await
                    .map_err(|e| e.to_string())?
                    .map_err(|e| e.to_string())?
                    .ok_or("the chosen picture is no longer kept")?;
                Ok((mime.unwrap_or_else(|| PICTURE.into()), bytes))
            }
            Source::File { path, mime } => {
                let bytes = tokio::fs::read(&path)
                    .await
                    .map_err(|e| format!("{}: {e}", path.display()))?;
                Ok((mime.unwrap_or_else(|| PICTURE.into()), bytes))
            }
            Source::Uploaded { attachment } => {
                let attachment: Attachment =
                    serde_json::from_value(attachment).map_err(|e| e.to_string())?;
                let me = Actor::canonicalize(&actor).map_err(|e| e.to_string())?;
                let fetched = social
                    .fetch_media(&actor, &MediaRef::attachment(&me, &attachment))
                    .await
                    .map_err(|e| e.to_string())?;
                Ok((attachment.mime, fetched.bytes))
            }
        }
    }
}

impl SocialAccountsUi {
    /// Keep `avatars` the pictures of the listed accounts: each read when
    /// where it comes from changed, and dropped with its account. A
    /// picture that changed is forgotten among `faces` too, so that what
    /// the account wrote shows the new one.
    pub fn load_avatars(self, faces: FacesUi) {
        // Where each picture shown, or being read, comes from.
        let asked: Signal<HashMap<String, Source>> = Signal::new(HashMap::new());
        rinch::Effect::new(move || {
            let wanted: HashMap<String, Source> = self.list.with(|list| {
                list.iter()
                    .filter_map(|row| {
                        let source = Source::of(&row.info.avatar)?;
                        Some((row.info.actor.to_ascii_lowercase(), source))
                    })
                    .collect()
            });
            untracked(|| {
                self.avatars
                    .update(|a| a.retain(|actor, _| wanted.contains_key(actor)));
                let before = asked.get();
                asked.set(wanted.clone());
                for (actor, source) in wanted {
                    if before.get(&actor) != Some(&source) {
                        if before.contains_key(&actor) {
                            faces.forget(&actor);
                        }
                        self.read_avatar(asked, actor, source);
                    }
                }
            });
        });
    }

    /// Read `actor`'s picture from `source`, shown once read unless it
    /// comes from somewhere else by then.
    fn read_avatar(self, asked: Signal<HashMap<String, Source>>, actor: String, source: Source) {
        let (reading, unread, wanted) = (actor.clone(), actor.clone(), source.clone());
        let started = on_engine(
            move |social: Social| source.read(social, reading),
            move |answer| {
                if asked.with(|a| a.get(&actor) != Some(&wanted)) {
                    return;
                }
                match answer.and_then(|read| read) {
                    Ok((mime, bytes)) => {
                        let url = data_url(&mime, &bytes);
                        self.avatars.update(|a| {
                            a.insert(actor, url);
                        });
                    }
                    Err(error) => {
                        tracing::debug!(%actor, %error, "the account's picture was not read");
                        // Asked again at the next reload.
                        asked.update(|a| {
                            a.remove(&actor);
                        });
                    }
                }
            },
        );
        if !started {
            asked.update(|a| {
                a.remove(&unread);
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_picture_comes_from_the_change_on_its_way_before_the_profile() {
        assert_eq!(Source::of(&SocialAvatar::None), None);
        assert_eq!(
            Source::of(&SocialAvatar::Url {
                url: "https://a.example/me.png".into()
            }),
            Some(Source::Profile {
                url: "https://a.example/me.png".into()
            })
        );
        let kept = SocialAvatar::Pending {
            media: DraftMedia::Kept {
                blob: "b1".into(),
                name: "avatar.png".into(),
                mime: Some("image/png".into()),
            },
        };
        assert_eq!(
            Source::of(&kept),
            Some(Source::Kept {
                blob: "b1".into(),
                mime: Some("image/png".into())
            })
        );
        let up = SocialAvatar::Pending {
            media: DraftMedia::Uploaded {
                attachment: json!({ "id": "a1" }),
            },
        };
        assert!(matches!(Source::of(&up), Some(Source::Uploaded { .. })));
    }
}
