//! The draft an article or memo is kept as (docs/ofscp.md "Writing"):
//! started when New post opens the editor, saved as the person types, its
//! files uploaded once it keeps them; Discard deletes it, and Publish sends
//! it through the outbox, after which the place's stream shows it being
//! sent. Changes to a post that can no longer be edited are not kept: the
//! editor closes and says why; or, when the post's time for edits is
//! over, stays open with what was typed, to copy, and says so, Save no
//! longer offered, until it is closed.

use postrinch_commands::{CommandError, SocialPlaceInfo};
use postrinch_store::{ContentKind, DraftMedia, PlaceRef, SocialDraft};
use rinch::{Effect, batch, untracked};

use crate::notice_object::Object;
use crate::social_draft_uploads::{
    cancel_draft_file, discard_draft, forget, stop_draft_uploads, upload_draft_file,
};
use crate::social_said::{said_command, sentence};
use crate::social_ui::{is_place, place_ref};
use crate::social_writer::{Writer, is_empty, media_of};
use crate::social_writer_places::first_choice;
use crate::state::State;

impl Writer {
    /// Keep the draft as it is now, and upload the files it has come to
    /// have; those it no longer has stop going up. With nothing left in
    /// it, the draft goes; changes to a post published already are kept
    /// also when they empty it, as Save then says. Nothing is kept once
    /// the post's time for edits is over ([`Writer::ended`]).
    pub(crate) fn save(self) {
        if self.ended.with(Option::is_some) {
            self.dirty.set(false);
            return;
        }
        let Some(draft) = self.draft_now() else {
            return;
        };
        let Some(commands) = crate::actions::commands() else {
            return;
        };
        self.dirty.set(false);
        let before = self.kept.get();
        if is_empty(&draft) && !self.is_editing() {
            if self.saved.get().is_some() {
                if let Err(error) = discard_draft(self.uploads, &draft.id, &draft.account) {
                    self.error.set(Some(error));
                }
                self.saved.set(None);
                self.kept.set(Vec::new());
            }
            return;
        }
        match commands.save_social_draft(&draft) {
            Ok(kept) => {
                self.saved.set(Some(kept.updated));
                let now = media_of(&kept);
                self.kept.set(now.clone());
                for media in now.iter().filter(|m| !before.contains(m)) {
                    self.upload(media);
                }
                for media in before.iter().filter(|m| !now.contains(m)) {
                    self.cancel(media);
                }
            }
            Err(CommandError::NotEditable(why)) => self.not_editable(&draft, &why),
            Err(CommandError::EditsOver(why)) => self.edits_over(&draft, &why),
            Err(e) => {
                self.dirty.set(true);
                self.error.set(Some(said_command(&e)));
            }
        }
    }

    /// The post `draft` changes can no longer be edited (deleted, most
    /// likely, since it was opened), so its changes were not kept, as
    /// `why` says: the editor closes, its files stop going up, and the
    /// window says so where the bar no longer can.
    fn not_editable(self, draft: &SocialDraft, why: &str) {
        forget(self.uploads, |u| u.draft == draft.id);
        stop_draft_uploads(&draft.account, &draft.id);
        let kind = match draft.kind {
            ContentKind::Article => "article",
            _ => "memo",
        };
        let of = match &draft.place {
            Some(place) => Object::place(&draft.account, place),
            None => Object::social_account(&draft.account),
        };
        self.notices
            .start_unasked("keep your changes", of)
            .failed(format!(
                "The {kind} you were editing can no longer be edited, so your changes \
                 to it were not kept. {}",
                sentence(why)
            ));
        self.clear();
    }

    /// The time for edits of the post `draft` changes is over, as `why`
    /// says: the changes kept for it are gone (the commands took them) and
    /// are kept no more. The editor stays open, showing what was typed so
    /// that it can be copied, and says so in place of Save; its files stop
    /// going up, and closing it lets the changes go.
    pub(crate) fn edits_over(self, draft: &SocialDraft, why: &str) {
        forget(self.uploads, |u| u.draft == draft.id);
        stop_draft_uploads(&draft.account, &draft.id);
        let kind = match draft.kind {
            ContentKind::Article => "article",
            _ => "memo",
        };
        batch(|| {
            self.ended.set(Some(format!(
                "{} Your changes to this {kind} can no longer be saved: copy what you \
                 need before you close it.",
                sentence(why)
            )));
            self.saved.set(None);
            self.kept.set(Vec::new());
            self.dirty.set(false);
            self.publish.set(false);
            self.error.set(None);
        });
    }

    /// Upload `media`, a file the kept draft has.
    pub(crate) fn upload(self, media: &DraftMedia) {
        if let Some(draft) = self.draft.get() {
            upload_draft_file(self.uploads, &self.account.get(), &draft, media);
        }
    }

    /// Stop uploading `media`, which the draft no longer has; it goes up
    /// again if the draft has it again by the time that is done.
    fn cancel(self, media: &DraftMedia) {
        let Some(draft) = self.draft.get() else {
            return;
        };
        let session = self.session.get();
        let file = media.clone();
        cancel_draft_file(
            self.uploads,
            &self.account.get(),
            &draft,
            media,
            move || {
                if self.still(session) && self.kept.with(|k| k.contains(&file)) {
                    self.upload(&file);
                }
            },
        );
    }

    /// Discard, once asked: the draft is deleted with its uploads, and the
    /// editor closes. Discard changes, editing a post: the changes kept
    /// for it go so, and it stays as published.
    pub fn discard(self) {
        if let Some(id) = self.draft.get()
            && let Err(error) = discard_draft(self.uploads, &id, &self.account.get())
        {
            self.discarding.set(false);
            self.error.set(Some(error));
            return;
        }
        self.clear();
    }
}

impl State {
    /// ✎ New post in a view's header: the article or memo left being
    /// written for one of the view's places, or for no place from one of
    /// their accounts, comes back ([`come_back_to`]); otherwise a new one
    /// starts, where the header is when that takes a post. Drafts lists
    /// those left, so its ✎ always starts one (social_drafts.rs).
    pub fn new_post(self) {
        if self.in_drafts() {
            return self.new_draft_post();
        }
        let social = self.social;
        let places = social.open_places();
        let view = social.open.get();
        let Some(commands) = crate::actions::commands() else {
            return;
        };
        let attempt = self
            .error
            .start("find a post being written", Object::new(""));
        let tab = social.shown_place().map(|p| place_ref(&p));
        if let Some(drafts) = attempt.ended(commands.social_drafts())
            && let Some(draft) = come_back_to(drafts, &places, tab.as_ref())
        {
            social.writer.open_draft(draft, true, &view);
            return;
        }
        let Some((kind, place)) = first_choice(&places, tab.as_ref()) else {
            return;
        };
        let attempt = self
            .error
            .start("start a post", Object::place(&place.account, &place.id));
        let started = commands.start_social_draft(&place.account, Some(&place.id), None, kind);
        if let Some(draft) = attempt.ended(started) {
            social.writer.open_draft(draft, false, &view);
        }
    }

    /// Publish: the post is queued in the outbox, the editor closes, and
    /// the place's stream shows it being sent. It waits for files still
    /// being read; the outbox waits for those still going up. Editing a
    /// post, this is Save, which queues the edit.
    pub fn publish_post(self) {
        let writer = self.social.writer;
        // Nothing can be saved of a post whose time for edits is over.
        if writer.ended.with(Option::is_some) {
            writer.publish.set(false);
            return;
        }
        if writer.joining.get() > 0 {
            writer.publish.set(true);
            return;
        }
        writer.publish.set(false);
        if writer.is_editing() {
            return self.save_post_edit();
        }
        let Some(commands) = crate::actions::commands() else {
            return;
        };
        // Kept first, so what was taken out stops going up.
        writer.save();
        let Some(draft) = writer.draft_now() else {
            return;
        };
        let Some(place) = writer.to.get() else {
            writer.error.set(Some("Choose where it goes first.".into()));
            writer.picking.set(true);
            return;
        };
        match commands.send_social(&draft) {
            Ok(_) => {
                writer.clear();
                self.queued_social(&draft.account);
                self.show_sent(place);
            }
            Err(e) => writer.error.set(Some(said_command(&e))),
        }
    }

    /// Show `place`'s stream, where a post just queued shows being sent:
    /// its tab in the open view, or the channel itself.
    fn show_sent(self, place: PlaceRef) {
        let places = self.social.open_places();
        if places.iter().any(|p| is_place(p, &place)) {
            if places.len() > 1 {
                self.choose_social_tab(Some(place));
            }
        } else {
            self.open_directory_channel(place);
        }
    }

    /// A Publish that waited for files being read goes once they are in.
    pub(crate) fn follow_writer(self) {
        let writer = self.social.writer;
        Effect::new(move || {
            if writer.publish.get() && writer.joining.get() == 0 {
                untracked(|| self.publish_post());
            }
        });
    }
}

/// Which of `drafts`, the most recently changed first, New post in a view
/// of `places` comes back to, with `tab` the place its header is about:
/// one written for that place, else for another of the view's places, else
/// for no place; the most recent of them.
fn come_back_to(
    drafts: Vec<SocialDraft>,
    places: &[SocialPlaceInfo],
    tab: Option<&PlaceRef>,
) -> Option<SocialDraft> {
    let rank = |d: &SocialDraft| match &d.place {
        Some(id)
            if tab.is_some_and(|t| t.id == *id && t.account.eq_ignore_ascii_case(&d.account)) =>
        {
            0
        }
        Some(_) => 1,
        None => 2,
    };
    // The first of the best, so the most recent of them.
    drafts
        .into_iter()
        .filter(|d| written_for(d, places))
        .min_by_key(rank)
}

/// Whether `draft` is an article or memo to come back to in a view of
/// `places`: written for one of them, or for no place now (its place went,
/// or it never had one) from one of their accounts.
fn written_for(draft: &SocialDraft, places: &[SocialPlaceInfo]) -> bool {
    let post = matches!(draft.kind, ContentKind::Article | ContentKind::Memo);
    let here = match &draft.place {
        Some(id) => {
            let place = PlaceRef {
                account: draft.account.clone(),
                id: id.clone(),
            };
            places.iter().any(|info| is_place(info, &place))
        }
        None => places
            .iter()
            .any(|info| info.place.account.eq_ignore_ascii_case(&draft.account)),
    };
    post && draft.reply_to.is_none() && draft.edits.is_none() && here
}

#[cfg(test)]
#[path = "social_writer_draft_tests.rs"]
mod tests;
