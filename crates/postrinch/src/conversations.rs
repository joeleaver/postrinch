//! How conversations show, as the person set it in Settings › Reading:
//! as conversations or one message at a time, newest or oldest at the top,
//! and which messages open in full when a conversation opens (the others
//! fold to one line). Kept in Postrinch's settings file (see appearance.rs).

use std::collections::HashSet;

use postrinch_commands::{Grouping, Thread};
use postrinch_model::ViewRows;
use postrinch_model::{Message, ProviderMessageId, ProviderThreadId};
use rinch::{Effect, batch, untracked};
use serde::{Deserialize, Serialize};

use crate::state::{PAGE, State};
use crate::ui::list::RowId;

/// Whether the list shows conversations or messages.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ShowMail {
    /// A message and its replies are one row, read together.
    #[default]
    Conversations,
    /// Every message is its own row, and an action changes only it.
    Messages,
}

/// Which end of a conversation is at the top.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Order {
    #[default]
    NewestFirst,
    OldestFirst,
}

/// Which of a conversation's messages open in full; the rest fold.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum OpenInFull {
    #[default]
    UnreadAndNewest,
    Newest,
    All,
}

/// The messages open in full in the open conversation: chosen by the
/// setting when the conversation opens, then by the person's clicks. Kept
/// for the conversation it was chosen for, so marking it read on open does
/// not fold what was unread.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Opened {
    pub thread: Option<ProviderThreadId>,
    pub messages: HashSet<String>,
}

/// The messages `rule` opens in full, of a thread's messages (oldest first).
pub fn opened_by(rule: OpenInFull, messages: &[Message]) -> HashSet<String> {
    let newest = messages.iter().max_by_key(|m| m.received).map(|m| &m.id);
    messages
        .iter()
        .filter(|m| match rule {
            OpenInFull::All => true,
            OpenInFull::Newest => Some(&m.id) == newest,
            OpenInFull::UnreadAndNewest => m.flags.unread || Some(&m.id) == newest,
        })
        .map(|m| m.id.0.clone())
        .collect()
}

/// A thread's messages in the order the setting shows them.
pub fn in_order(order: Order, thread: &Thread) -> Vec<Message> {
    let mut messages = thread.messages.clone();
    messages.sort_by_key(|m| m.received);
    if order == Order::NewestFirst {
        messages.reverse();
    }
    messages
}

impl State {
    /// How the list groups mail: as the view shown (or the search, as
    /// the panel has it) chooses, else as Settings › Reading says.
    pub fn grouping(self) -> Grouping {
        let own = if self.search.get().is_some() {
            self.view_edit.with(|e| {
                e.as_ref()
                    .filter(|e| e.kind == crate::view_edit::Editing::Search)
                    .and_then(|e| e.draft.rows)
            })
        } else {
            self.shown_view().and_then(|v| v.rows)
        };
        match own {
            Some(ViewRows::Conversations) => Grouping::Conversations,
            Some(ViewRows::Messages) => Grouping::Messages,
            None => match self.show_mail.get() {
                ShowMail::Conversations => Grouping::Conversations,
                ShowMail::Messages => Grouping::Messages,
            },
        }
    }

    /// What a view's rows are when it doesn't choose: Settings' choice.
    pub fn default_rows(self) -> ViewRows {
        match self.show_mail.get() {
            ShowMail::Conversations => ViewRows::Conversations,
            ShowMail::Messages => ViewRows::Messages,
        }
    }

    /// Open a row of the list.
    pub fn open_row(self, row: RowId) {
        self.select(Some(row));
    }

    /// Open a row, or none; a message opens on its own again. Any
    /// selection of several is let go of, and the reading pane no longer
    /// speaks of the last batch.
    pub fn select(self, row: Option<RowId>) {
        batch(|| {
            self.picking.rows.update(crate::picking::Selection::clear);
            self.picking.told.set(None);
            self.whole_conversation.set(false);
            self.selected.set(row);
        });
    }

    /// Keep the open conversation whole: its messages known only by their
    /// headers download at once, as the person is reading them.
    pub fn download_open(self) {
        Effect::new(move || {
            let Some(thread) = self.thread.get() else {
                return;
            };
            let waiting = untracked(|| self.waiting_in(&thread));
            if !waiting.is_empty() {
                let summary = &thread.summary;
                self.download_now(summary.account.clone(), &summary.id, waiting);
            }
        });
    }

    /// The messages of `thread` to download because it is open: none of
    /// one that loaded once the person had left it.
    fn waiting_in(self, thread: &Thread) -> Vec<ProviderMessageId> {
        if !self.is_selected(thread) {
            return Vec::new();
        }
        let waiting = thread.messages.iter().filter(|m| !m.downloaded);
        waiting.map(|m| m.id.clone()).collect()
    }

    /// Whether `thread` is the conversation open.
    fn is_selected(self, thread: &Thread) -> bool {
        let of = &thread.summary;
        self.selected.with(|open| {
            open.as_ref()
                .is_some_and(|(account, id, _)| *account == of.account && *id == of.id)
        })
    }

    /// The open message, when mail is read one message at a time.
    pub fn open_message_id(self) -> Option<postrinch_model::ProviderMessageId> {
        self.selected.get().and_then(|(_, _, message)| message)
    }

    /// Choose which messages open in full whenever another conversation
    /// opens.
    pub fn open_by_setting(self) {
        Effect::new(move || {
            let Some(thread) = self.thread.get() else {
                return;
            };
            let id = Some(thread.summary.id.clone());
            if untracked(|| self.opened.with(|o| o.thread == id)) {
                return;
            }
            let rule = untracked(|| self.open_in_full.get());
            self.opened.set(Opened {
                thread: id,
                messages: opened_by(rule, &thread.messages),
            });
        });
    }

    /// Whether a message of the open conversation shows in full.
    pub fn is_open(self, message: &Message) -> bool {
        self.opened.with(|o| o.messages.contains(&message.id.0))
    }

    /// Open one folded message in full.
    pub fn open_message(self, message: &Message) {
        let id = message.id.0.clone();
        self.opened.update(|o| {
            o.messages.insert(id);
        });
    }

    /// Open every message of the open conversation in full.
    pub fn open_all(self) {
        let Some(thread) = self.thread.get() else {
            return;
        };
        self.opened.update(|o| {
            o.messages = opened_by(OpenInFull::All, &thread.messages);
        });
    }

    pub fn set_show_mail(self, choice: ShowMail) {
        batch(|| {
            self.selected.set(None);
            self.whole_conversation.set(false);
            self.shown.set(PAGE);
            self.show_mail.set(choice);
        });
        self.save_settings("show_mail", |s| s.show_mail = choice);
    }

    pub fn set_order(self, choice: Order) {
        self.order.set(choice);
        self.save_settings("order", |s| s.order = choice);
    }

    pub fn set_open_in_full(self, choice: OpenInFull) {
        self.open_in_full.set(choice);
        self.save_settings("open_in_full", |s| s.open_in_full = choice);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use postrinch_model::{EmailAddress, Flags, MessageHeaders, ThreadSummary, Timestamp};

    fn message(id: &str, at: i64, unread: bool) -> Message {
        Message {
            account: EmailAddress::parse("me@example.com").unwrap(),
            id: ProviderMessageId(id.into()),
            thread: ProviderThreadId("t".into()),
            headers: MessageHeaders::default(),
            received: Timestamp::from_millis(at),
            labels: Vec::new(),
            flags: Flags {
                unread,
                ..Flags::default()
            },
            snippet: String::new(),
            body_text: String::new(),
            attachments: Vec::new(),
            size: 0,
            downloaded: true,
        }
    }

    #[test]
    fn only_the_open_conversations_messages_download() {
        let state = State::with(crate::appearance::Settings::default());
        let mut waits = message("waits", 1, false);
        waits.downloaded = false;
        let account = waits.account.clone();
        let thread = Thread {
            summary: ThreadSummary {
                account: account.clone(),
                id: ProviderThreadId("t".into()),
                subject: String::new(),
                participants: Vec::new(),
                latest: Timestamp::from_millis(2),
                snippet: String::new(),
                message_count: 2,
                unread_count: 0,
                starred: false,
                has_attachments: false,
                labels: Vec::new(),
                replied_last: None,
            },
            messages: vec![waits.clone(), message("here", 2, false)],
        };
        let open = |account: &EmailAddress, id: &str, message: Option<ProviderMessageId>| {
            state.selected.set(Some((
                account.clone(),
                ProviderThreadId(id.into()),
                message,
            )));
            state.waiting_in(&thread)
        };
        assert_eq!(open(&account, "t", None), [waits.id.clone()]);
        // One message of it read on its own opens it as well.
        let alone = Some(ProviderMessageId("here".into()));
        assert_eq!(open(&account, "t", alone), [waits.id]);
        assert!(open(&account, "another", None).is_empty(), "left");
        let other = EmailAddress::parse("other@example.com").unwrap();
        assert!(open(&other, "t", None).is_empty(), "another account's");
        state.selected.set(None);
        assert!(state.waiting_in(&thread).is_empty(), "nothing open");
    }

    fn ids(set: HashSet<String>) -> Vec<String> {
        let mut ids: Vec<String> = set.into_iter().collect();
        ids.sort();
        ids
    }

    #[test]
    fn unread_and_the_newest_open_the_rest_fold() {
        let messages = [
            message("a", 1, false),
            message("b", 2, true),
            message("c", 3, false),
        ];
        assert_eq!(
            ids(opened_by(OpenInFull::UnreadAndNewest, &messages)),
            ["b", "c"]
        );
        assert_eq!(ids(opened_by(OpenInFull::Newest, &messages)), ["c"]);
        assert_eq!(ids(opened_by(OpenInFull::All, &messages)), ["a", "b", "c"]);
    }
}
