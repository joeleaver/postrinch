//! Choosing in Drafts (social_drafts.rs): an article or memo opens in the
//! editor beside the list; a reply or message left unsent in a composer
//! opens its place, the composer there holding it, after the authoring
//! mockup's "Drafts". ✎ New post there starts a post with where it goes
//! still to choose. Discard on a row, once asked, deletes its draft,
//! wherever it is being written, also one that can no longer be opened.

use postrinch_commands::{ALL_CHANNELS, DRAFTS, MESSAGES};
use postrinch_store::{ContentKind, PlaceKind, PlaceRef, SocialDraft};

use crate::notice_object::Object;
use crate::social_compose_held::{tab_key, thread_key};
use crate::social_draft_uploads::discard_draft;
use crate::social_said::said_command;
use crate::social_stream::MessageAt;
use crate::social_writer_edit::post_kind;
use crate::social_writer_places::POST_KINDS;
use crate::state::State;

impl State {
    /// Whether Drafts is the open view.
    pub fn in_drafts(self) -> bool {
        self.social.open.with(|open| open == DRAFTS)
    }

    /// A row of Drafts chosen, its draft as it is kept now: an article or
    /// memo opens in the editor beside the list, a reply or message in
    /// its place's composer.
    pub fn open_listed_draft(self, id: &str) {
        let writer = self.social.writer;
        if writer.draft.with(|d| d.as_deref() == Some(id)) {
            return;
        }
        let Some(commands) = crate::actions::commands() else {
            return;
        };
        let attempt = self.error.start("open a draft", Object::new(""));
        let Some(draft) = attempt.ended(commands.social_draft(id)) else {
            return;
        };
        match draft {
            Some(draft) if draft.kind == ContentKind::Chat => self.open_composer_draft(draft),
            Some(draft) => writer.open_draft(draft, true, DRAFTS),
            // Gone since the list was loaded: the list loads again.
            None => self.social.changed.update(|n| *n += 1),
        }
    }

    /// Discard on a row of Drafts, once asked: the draft is deleted with
    /// its uploads, and goes from the list. Where it is being written, it
    /// goes from there too: the editor closes on it, and a composer holding
    /// it is emptied, or goes back to what was written before ✎.
    pub fn discard_listed_draft(self, id: &str) {
        let attempt = self.error.start("discard a draft", Object::new(""));
        attempt.ended(self.discarded(id));
        self.social.changed.update(|n| *n += 1);
    }

    /// [`State::discard_listed_draft`]'s work.
    fn discarded(self, id: &str) -> Result<(), String> {
        let commands = crate::actions::commands().ok_or(NOT_READY)?;
        let found = commands.social_draft(id).map_err(|e| said_command(&e))?;
        // Gone already: there is nothing more to do.
        let Some(draft) = found else {
            return Ok(());
        };
        let writer = self.social.writer;
        discard_draft(writer.uploads, id, &draft.account)?;
        if writer.draft.with(|d| d.as_deref() == Some(id)) {
            writer.clear();
        }
        let stream = self.social.stream;
        for composer in [stream.composer, stream.thread_composer] {
            if let Some(message) = composer.message_writing(id) {
                composer.done(message);
            }
        }
        Ok(())
    }

    /// A reply or message left in a composer: its place opens, in All
    /// channels or Messages, with the thread or post a reply answers, and
    /// the composer there holds it. What was being written there is kept
    /// as a draft of its own.
    fn open_composer_draft(self, draft: SocialDraft) {
        let of = match &draft.place {
            Some(place) => Object::place(&draft.account, place),
            None => Object::new(""),
        };
        let attempt = self.error.start("open a draft", of);
        let Some(goes) = attempt.ended(where_it_goes(&draft)) else {
            return;
        };
        let (composer, key) = match &goes.answered {
            Some(at) => (self.social.stream.thread_composer, thread_key(at)),
            None => (
                self.social.stream.composer,
                tab_key(goes.view, Some(&goes.place)),
            ),
        };
        if let Err(error) = composer.hold_draft(&key, draft) {
            let of = Object::place(&goes.place.account, &goes.place.id);
            self.error.start("open a draft", of).failed(error);
            return;
        }
        self.open_social_view(goes.view);
        self.choose_social_tab(Some(goes.place));
        match goes.answered {
            Some(at) if goes.post => self.open_social_post(at),
            Some(at) => self.open_social_thread_at(at),
            None => {}
        }
    }

    /// ✎ New post in Drafts, which has no places of its own: a new
    /// article, or a memo from an account that may post only those, with
    /// where it goes still to be chosen.
    pub(crate) fn new_draft_post(self) {
        let places = self.social.writer.places.get();
        let Some(place) = places
            .iter()
            .find(|p| POST_KINDS.iter().any(|k| p.may_post.contains(k)))
        else {
            return;
        };
        let Some(commands) = crate::actions::commands() else {
            return;
        };
        let kind = POST_KINDS
            .into_iter()
            .find(|k| place.may_post.contains(k))
            .unwrap_or(ContentKind::Article);
        let account = place.place.account.clone();
        let attempt = self.error.start("start a post", Object::new(""));
        let started = commands.start_social_draft(&account, None, None, kind);
        if let Some(draft) = attempt.ended(started) {
            self.social.writer.open_draft(draft, false, DRAFTS);
        }
    }
}

/// Where a reply or message left in a composer is written for.
struct Goes {
    /// All channels, or Messages for a private conversation.
    view: &'static str,
    place: PlaceRef,
    /// The message a reply answers, which its thread or the reader shows.
    answered: Option<MessageAt>,
    /// Whether that is an article or memo, which the reader shows.
    post: bool,
}

/// Where `draft` is written for, as the store has it now; or why it can't
/// be opened there.
fn where_it_goes(draft: &SocialDraft) -> Result<Goes, String> {
    let commands = crate::actions::commands().ok_or(NOT_READY)?;
    let Some(id) = draft.place.clone() else {
        return Err("Where it was written for is gone, so there is nowhere to send it.".into());
    };
    let place = PlaceRef {
        account: draft.account.clone(),
        id,
    };
    let info = commands
        .social_place(&place.account, &place.id)
        .map_err(|e| said_command(&e))?;
    let view = match info.place.kind {
        PlaceKind::Conversation => MESSAGES,
        PlaceKind::Channel => ALL_CHANNELS,
    };
    let (answered, post) = match &draft.reply_to {
        Some(reply_to) => {
            let found = commands
                .social_message(&place.account, &place.id, reply_to)
                .map_err(|e| said_command(&e))?;
            let item = found.ok_or("The message it answers is no longer here.")?;
            let post = post_kind(&item.message.kind).is_some();
            (Some(MessageAt::of(&item)), post)
        }
        None => (None, false),
    };
    Ok(Goes {
        view,
        place,
        answered,
        post,
    })
}

/// Said before the window has its services.
const NOT_READY: &str = "Postrinch isn\u{2019}t ready to open drafts yet.";

#[cfg(test)]
#[path = "social_drafts_open_tests.rs"]
mod tests;
