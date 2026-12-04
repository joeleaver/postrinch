//! Sending what a composer holds (docs/ofscp.md "Writing"): queued in the
//! outbox for the place it was written for, or saved as an edit, once the
//! files being read for it are in.

use postrinch_commands::Commands;
use postrinch_store::{ContentKind, PlaceRef, SocialContent};

use crate::social_compose::{Composer, Editing, draft_of, sendable};
use crate::social_compose_held::Held;

/// What Send did.
#[derive(Debug, PartialEq)]
pub enum Sent {
    /// Nothing: there is nothing to send or nowhere to, or the composer
    /// says what went wrong.
    Not,
    /// It goes once the files being read for it are in.
    Waits,
    /// A post was queued from `account`, in the stream it was written for.
    Posted {
        account: String,
        /// For a message in a place's stream: what its composer wrote for,
        /// and the place.
        stream: Option<(String, PlaceRef)>,
    },
    /// An edit of `account`'s was queued.
    Edited { account: String },
}

/// Send the message numbered `message`.
pub fn send(commands: &Commands, composer: Composer, message: u64) -> Sent {
    let Some(held) = composer.held_of(message) else {
        return Sent::Not;
    };
    if held.joining > 0 {
        composer.change(message, |h| h.send = true);
        return Sent::Waits;
    }
    composer.change(message, |h| h.send = false);
    let sent = match &held.editing {
        Some(editing) => save_edit(commands, composer, &held, editing),
        None => post(commands, composer, message, &held),
    };
    match sent {
        Ok(sent) => sent,
        Err(error) => {
            composer.say(message, error);
            Sent::Not
        }
    }
}

fn post(
    commands: &Commands,
    composer: Composer,
    message: u64,
    held: &Held,
) -> Result<Sent, String> {
    if !sendable(&held.text, held.tray.len()) {
        return Ok(Sent::Not);
    }
    composer.pin(message);
    let Some(to) = composer.held_of(message).and_then(|h| h.to) else {
        return Ok(Sent::Not);
    };
    let id = composer.start_draft(commands, message)?;
    let files = held.tray.iter().map(|i| i.media.clone()).collect();
    commands
        .send_social(&draft_of(&id, &to, ContentKind::Chat, &held.text, files))
        .map_err(|e| crate::social_said::said_command(&e))?;
    let key = composer.key_of(message);
    composer.forget(|u| u.draft == id);
    composer.done(message);
    let account = to.place.account.clone();
    let stream = match to.reply_to {
        None => key.map(|key| (key, to.place)),
        Some(_) => None,
    };
    Ok(Sent::Posted { account, stream })
}

/// Save, editing: the message's new text, its files kept, any added
/// uploaded first.
fn save_edit(
    commands: &Commands,
    composer: Composer,
    held: &Held,
    editing: &Editing,
) -> Result<Sent, String> {
    let content = SocialContent {
        body: held.text.trim().to_owned(),
        title: None,
        tags: Vec::new(),
        cover: None,
        attachments: held.tray.iter().map(|i| i.media.clone()).collect(),
    };
    if content.body.is_empty() && content.attachments.is_empty() {
        return Err("Write something, or delete the message instead.".into());
    }
    let at = &editing.at;
    commands
        .edit_social_message(&at.account, &at.place, &at.id, &content)
        .map_err(|e| crate::social_said::said_command(&e))?;
    composer.done(held.message);
    Ok(Sent::Edited {
        account: at.account.clone(),
    })
}

#[cfg(test)]
#[path = "social_send_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "social_send_fake_tests.rs"]
mod fake_tests;
