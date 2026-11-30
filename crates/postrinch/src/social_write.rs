//! What the person does to messages in a stream or thread (docs/ofscp.md
//! "Reading", "Writing"), through the `social/` commands: open a thread or
//! close it, scroll back for older messages, react, delete, and send or
//! edit from a composer. Each is queued in the outbox and shows at once;
//! the engine sends it.

use postrinch_commands::SocialItem;
use postrinch_store::{ContentKind, PlaceRef, SocialContent};
use rinch::batch;

use crate::social_compose::{Composer, Editing};
use crate::social_stream::{MessageAt, PAGE};
use crate::state::State;

impl State {
    /// "N replies" or ↩: open the thread `item` is in beside the stream.
    pub fn open_social_thread(self, item: &SocialItem) {
        batch(|| {
            self.social.stream.menu.set(None);
            self.social.stream.thread.set(Some(MessageAt::of(item)));
        });
    }

    /// ✕ on the thread.
    pub fn close_social_thread(self) {
        self.social.stream.thread.set(None);
    }

    /// The stream was scrolled to its oldest message: show a page more,
    /// when there is one.
    pub fn show_older_social(self) {
        let older = self
            .social
            .stream
            .loaded
            .with(|l| l.as_ref().is_some_and(|l| l.older));
        let limit = self.social.stream.limit.get();
        let shown = self
            .social
            .stream
            .loaded
            .with(|l| l.as_ref().map_or(0, |l| l.messages.len()));
        // Only once what was asked for is in: a scroll that goes on while
        // a page loads asks once.
        if older && shown >= limit {
            self.social.stream.limit.set(limit + PAGE);
        }
    }

    /// A reaction chip, or one chosen from ☺: add it, or take it back when
    /// it is the person's already.
    pub fn react_social(self, item: &SocialItem, key: &str) {
        self.social.stream.menu.set(None);
        let Some(commands) = crate::actions::commands() else {
            return;
        };
        let m = &item.message;
        let mine = m.reactions.iter().any(|r| r.key == key && r.mine);
        match commands.react_social(&m.account, &m.place, &m.id, key, !mine) {
            Ok(_) => self.bump_social_stream(),
            Err(e) => self.error.set(Some(e.to_string())),
        }
    }

    /// ⋯ › Mark unread.
    pub fn mark_social_unread(self, item: &SocialItem) {
        self.social.stream.menu.set(None);
        let Some(commands) = crate::actions::commands() else {
            return;
        };
        let m = &item.message;
        match commands.mark_social_unread(&m.account, &m.place, &m.id) {
            Ok(()) => {
                let at = MessageAt::of(item);
                self.social.stream.kept_unread.update(|kept| kept.push(at));
                self.bump_social_stream();
            }
            Err(e) => self.error.set(Some(e.to_string())),
        }
    }

    /// ⋯ › Delete…: ask first, as a deletion can't be taken back once its
    /// provider has it.
    pub fn ask_delete_social(self, item: &SocialItem) {
        batch(|| {
            self.social.stream.menu.set(None);
            self.social.stream.deleting.set(Some(item.clone()));
        });
    }

    /// Delete, confirmed: the message, or a post not yet sent taken back.
    pub fn delete_social(self) {
        let Some(item) = self.social.stream.deleting.get() else {
            return;
        };
        self.social.stream.deleting.set(None);
        let Some(commands) = crate::actions::commands() else {
            return;
        };
        let m = &item.message;
        match commands.delete_social_message(&m.account, &m.place, &m.id) {
            Ok(_) => {
                // The thread of a message taken back is gone with it.
                let open = self.social.stream.thread.get();
                if open.is_some_and(|t| t.id == m.id) {
                    self.social.stream.thread.set(None);
                }
                self.bump_social_stream();
            }
            Err(e) => self.error.set(Some(e.to_string())),
        }
    }

    /// Send what a composer holds to `place`, answering `reply_to` there:
    /// it shows at once, faded until its provider has it, and the
    /// composer empties for the next. Its files upload first (Engine IV).
    pub fn send_social(self, composer: Composer, place: &PlaceRef, reply_to: Option<&str>) {
        if let Some(editing) = composer.editing.get() {
            self.save_social_message_edit(composer, &editing);
            return;
        }
        if !composer.ready() {
            return;
        }
        let Some(commands) = crate::actions::commands() else {
            return;
        };
        let id = match composer.draft_id.get() {
            Some(id) => id,
            None => match commands.start_social_draft(
                &place.account,
                Some(&place.id),
                reply_to,
                ContentKind::Chat,
            ) {
                Ok(draft) => {
                    composer.draft_id.set(Some(draft.id.clone()));
                    draft.id
                }
                Err(e) => {
                    composer.error.set(Some(e.to_string()));
                    return;
                }
            },
        };
        let draft = composer.draft(&id, place, reply_to, ContentKind::Chat);
        match commands.send_social(&draft) {
            Ok(_) => {
                batch(|| {
                    composer.clear();
                    if reply_to.is_none() {
                        self.social.stream.posting_to.set(Some(place.clone()));
                    }
                });
                self.bump_social_stream();
            }
            Err(e) => composer.error.set(Some(e.to_string())),
        }
    }

    /// ✎ on the person's own message: write it again in the composer of
    /// the pane it is in.
    pub fn edit_social(self, composer: Composer, item: &SocialItem) {
        self.social.stream.menu.set(None);
        composer.edit(item);
    }

    /// Save, editing: the message's new text, its files kept, any added
    /// uploaded first.
    fn save_social_message_edit(self, composer: Composer, editing: &Editing) {
        let Some(commands) = crate::actions::commands() else {
            return;
        };
        let content = SocialContent {
            body: composer.text.get().trim().to_owned(),
            title: None,
            tags: Vec::new(),
            cover: None,
            attachments: composer.attachments(),
        };
        if content.body.is_empty() && content.attachments.is_empty() {
            composer.error.set(Some(
                "Write something, or delete the message instead.".into(),
            ));
            return;
        }
        let at = &editing.at;
        match commands.edit_social_message(&at.account, &at.place, &at.id, &content) {
            Ok(_) => {
                composer.clear();
                self.bump_social_stream();
            }
            Err(e) => composer.error.set(Some(e.to_string())),
        }
    }

    /// What the stream and the counts show changed here: load them again.
    fn bump_social_stream(self) {
        self.social.changed.update(|n| *n += 1);
    }
}
