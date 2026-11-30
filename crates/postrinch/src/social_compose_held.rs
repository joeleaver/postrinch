//! What a composer keeps for elsewhere: each view's tab, and each thread,
//! has its own half-written message, so one never goes to another place
//! than it was written for, and what was being written comes back after
//! editing a sent message.

use rinch::prelude::*;

use crate::social_compose::{Composer, Editing, TrayItem};

/// A message being written: what the composer's signals hold.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Held {
    pub text: String,
    pub tray: Vec<TrayItem>,
    pub draft_id: Option<String>,
    pub editing: Option<Editing>,
    /// What was being written before ✎, to come back to.
    pub before: Option<Box<Held>>,
}

impl Held {
    /// Whether there is nothing in it worth keeping.
    pub fn is_empty(&self) -> bool {
        self.text.is_empty() && self.tray.is_empty() && self.editing.is_none()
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
            draft_id: self.draft_id.get(),
            editing: self.editing.get(),
            before: self.before.get(),
        }
    }

    /// Write `held`.
    pub fn put(self, held: Held) {
        batch(|| {
            self.text.set(held.text);
            self.tray.set(held.tray);
            self.draft_id.set(held.draft_id);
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
    use super::*;

    #[test]
    fn each_place_keeps_its_own_half_written_message() {
        let c = Composer::new();
        c.write_for("general");
        c.text.set("for general".into());
        c.draft_id.set(Some("d1".into()));
        c.write_for("help");
        assert_eq!(c.text.get(), "");
        assert_eq!(c.draft_id.get(), None);
        c.text.set("for help".into());
        c.write_for("general");
        assert_eq!(c.text.get(), "for general");
        assert_eq!(c.draft_id.get().as_deref(), Some("d1"));
        c.write_for("help");
        assert_eq!(c.text.get(), "for help");
    }

    #[test]
    fn a_file_that_arrives_late_joins_the_message_it_was_for() {
        let c = Composer::new();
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
        let c = Composer::new();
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
