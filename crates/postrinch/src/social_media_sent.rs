//! How far the files of messages being sent are up, as the engine tells
//! it, for the boxes and cards showing them.

use std::collections::HashMap;

use postrinch_social::{DraftUploadState, LiveEvent};
use rinch::prelude::*;

use crate::social_media::{draft_key, draft_keys};

/// Keep in `sending` what `event` says of files going up, from sync's
/// threads; `None` when events were missed.
pub fn note_media(sending: Signal<HashMap<String, (u64, u64)>>, event: Option<&LiveEvent>) {
    let about = matches!(
        event,
        None | Some(
            LiveEvent::Uploading(_)
                | LiveEvent::DraftUpload(_)
                | LiveEvent::Sent { .. }
                | LiveEvent::NotSent { .. }
        )
    );
    if about {
        let event = event.cloned();
        sending.update_send(move |s| note_sent(s, event.as_ref()));
    }
}

/// Keep in `sending` what `event` says of files going up (by
/// [`crate::social_media::Media::key`]); `None` when events were missed,
/// and their ends may be among those.
fn note_sent(sending: &mut HashMap<String, (u64, u64)>, event: Option<&LiveEvent>) {
    match event {
        Some(LiveEvent::Uploading(p)) => {
            let key = draft_key(&p.account, &p.client_id, &p.media);
            if p.sent < p.total {
                sending.insert(key, (p.sent, p.total));
            } else {
                sending.remove(&key);
            }
        }
        Some(
            LiveEvent::Sent {
                account, client_id, ..
            }
            | LiveEvent::NotSent {
                account, client_id, ..
            },
        ) => {
            let of = draft_keys(account, client_id);
            sending.retain(|key, _| !key.starts_with(&of));
        }
        // Of a queued message too: it has its draft's id.
        Some(LiveEvent::DraftUpload(upload)) => {
            if !matches!(upload.state, DraftUploadState::Uploading { .. }) {
                sending.remove(&draft_key(&upload.account, &upload.draft, &upload.media));
            }
        }
        Some(_) => {}
        None => sending.clear(),
    }
}

#[cfg(test)]
#[path = "social_media_sent_tests.rs"]
mod tests;
