//! What a composer keeps for elsewhere: each view's tab, and each thread,
//! has its own half-written message, so one never goes to another place
//! than it was written for, and what was being written comes back after
//! editing a sent message.

use rinch::prelude::*;

use postrinch_store::DraftMedia;

use crate::social_compose::{Composer, Editing, TrayItem};
use crate::social_compose_upload::DraftAt;

/// A message being written: what the composer's signals hold.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Held {
    pub text: String,
    pub tray: Vec<TrayItem>,
    pub draft: Option<DraftAt>,
    pub editing: Option<Editing>,
    /// What was being written before ✎, to come back to.
    pub before: Option<Box<Held>>,
}

impl Held {
    /// Whether there is nothing in it worth keeping.
    pub fn is_empty(&self) -> bool {
        self.text.is_empty() && self.tray.is_empty() && self.editing.is_none()
    }

    /// Whether `media` is in its tray.
    pub fn has(&self, media: &DraftMedia) -> bool {
        self.tray.iter().any(|i| i.media == *media)
    }

    /// Whether the draft `id` is being written in it.
    fn writes(&self, id: &str) -> bool {
        self.draft.as_ref().is_some_and(|d| d.id == id)
            || self.before.as_ref().is_some_and(|b| b.writes(id))
    }
}

impl Composer {
    /// Write for `key` (a view's tab, or a thread) from now on: what was
    /// being written for the last one is kept, and what was being written
    /// for this one comes back.
    pub fn write_for(self, key: &str) {
        let last = self.key.get();
        if last == key {
            return;
        }
        // Its text too, typed since it was last saved.
        self.keep_draft(&last);
        batch(|| {
            let now = self.held();
            let next = self
                .elsewhere
                .with(|e| e.get(key).cloned())
                .unwrap_or_default();
            self.elsewhere.update(|e| {
                e.remove(key);
                if !now.is_empty() {
                    e.insert(last, now);
                }
            });
            self.key.set(key.to_owned());
            self.error.set(None);
            self.put(next);
        });
    }

    /// What is being written.
    pub fn held(self) -> Held {
        Held {
            text: self.text.get(),
            tray: self.tray.get(),
            draft: self.draft.get(),
            editing: self.editing.get(),
            before: self.before.get(),
        }
    }

    /// What is being written for `key`.
    pub fn held_for(self, key: &str) -> Held {
        if self.key.get() == key {
            return self.held();
        }
        self.elsewhere
            .with(|e| e.get(key).cloned())
            .unwrap_or_default()
    }

    /// What is written for `key` is kept as `draft`.
    pub(crate) fn set_draft(self, key: &str, draft: Option<DraftAt>) {
        if self.key.get() == key {
            self.draft.set(draft);
        } else {
            self.elsewhere
                .update(|e| e.entry(key.to_owned()).or_default().draft = draft);
        }
    }

    /// Whether the draft `id` is being written here, for any place.
    pub(crate) fn writing(self, id: &str) -> bool {
        self.held().writes(id) || self.elsewhere.with(|e| e.values().any(|h| h.writes(id)))
    }

    /// Write `held`.
    pub fn put(self, held: Held) {
        batch(|| {
            self.text.set(held.text);
            self.tray.set(held.tray);
            self.draft.set(held.draft);
            self.editing.set(held.editing);
            self.before.set(held.before);
        });
    }

    /// Change the tray of what is written for `key`, wherever that is now:
    /// a file read or pasted may arrive after the person has moved on.
    pub fn with_tray(self, key: &str, change: impl FnOnce(&mut Vec<TrayItem>)) {
        if self.key.get() == key {
            self.tray.update(change);
        } else {
            self.elsewhere
                .update(|e| change(&mut e.entry(key.to_owned()).or_default().tray));
        }
    }
}

#[cfg(test)]
mod tests {
    use postrinch_store::PlaceRef;

    use super::*;
    use crate::social_compose_upload::WriteTo;

    fn draft(id: &str) -> DraftAt {
        DraftAt {
            id: id.into(),
            to: WriteTo {
                place: PlaceRef {
                    account: "sam@forumall.example".into(),
                    id: "p".into(),
                },
                reply_to: None,
            },
        }
    }

    #[test]
    fn a_draft_put_aside_is_still_being_written() {
        let c = Composer::new(Signal::new(Vec::new()));
        c.write_for("general");
        c.text.set("hi".into());
        c.draft.set(Some(draft("d1")));
        c.write_for("help");
        assert!(c.writing("d1"));
        assert!(!c.writing("d2"));
        c.write_for("general");
        c.begin_edit(
            crate::social_stream::MessageAt {
                account: "sam@forumall.example".into(),
                place: "p".into(),
                id: "m".into(),
            },
            "sent".into(),
            Vec::new(),
        );
        assert!(c.writing("d1"), "waiting behind ✎");
    }

    #[test]
    fn each_place_keeps_its_own_half_written_message() {
        let c = Composer::new(Signal::new(Vec::new()));
        c.write_for("general");
        c.text.set("for general".into());
        c.draft.set(Some(draft("d1")));
        c.write_for("help");
        assert_eq!(c.text.get(), "");
        assert_eq!(c.draft.get(), None);
        c.text.set("for help".into());
        c.write_for("general");
        assert_eq!(c.text.get(), "for general");
        assert_eq!(c.draft.get(), Some(draft("d1")));
        c.write_for("help");
        assert_eq!(c.text.get(), "for help");
    }

    #[test]
    fn a_file_that_arrives_late_joins_the_message_it_was_for() {
        let c = Composer::new(Signal::new(Vec::new()));
        c.write_for("general");
        c.write_for("help");
        let item = crate::social_compose::uploaded_item(serde_json::json!({ "id": "a" }));
        c.with_tray("general", |t| t.push(item));
        assert!(c.tray.get().is_empty());
        c.write_for("general");
        assert_eq!(c.tray.get().len(), 1);
    }

    #[test]
    fn done_editing_what_was_being_written_comes_back() {
        let c = Composer::new(Signal::new(Vec::new()));
        c.write_for("general");
        c.text.set("half written".into());
        c.begin_edit(
            crate::social_stream::MessageAt {
                account: "sam@forumall.example".into(),
                place: "p".into(),
                id: "m".into(),
            },
            "sent words".into(),
            Vec::new(),
        );
        assert_eq!(c.text.get(), "sent words");
        c.clear();
        assert_eq!(c.text.get(), "half written");
        assert!(c.editing.get().is_none());
        c.clear();
        assert_eq!(c.text.get(), "");
    }
}
