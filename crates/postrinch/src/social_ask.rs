//! The note that goes with asking to join a group
//! (design/mockups/ofscp-joining.html, "Ask to join"): opened under the
//! group on All channels, optional, and kept with the provider's reason
//! when it is refused.

use crate::social_directory::{GroupAt, filtered};
use crate::social_join::{JoinUi, browsing};
use crate::state::{State, View};

/// A note being written to a group's managers.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AskNote {
    pub text: String,
    /// Why the group's provider refused it, until it is changed.
    pub trouble: Option<String>,
}

impl AskNote {
    /// The text changed: what was wrong with the last one is not with this.
    pub fn typed(&mut self, text: String) {
        self.text = text;
        self.trouble = None;
    }

    /// What is sent: nothing, when nothing is written.
    pub fn message(&self) -> Option<String> {
        let text = self.text.trim();
        (!text.is_empty()).then(|| text.to_owned())
    }
}

impl State {
    /// "Ask to join": open the note under the group.
    pub fn open_ask(self, at: &GroupAt) {
        let ui = self.social.join;
        if ui.notes.with(|n| n.contains_key(at)) {
            return;
        }
        ui.note_opened.set(Some(at.clone()));
        ui.notes.update(|notes| {
            notes.insert(at.clone(), AskNote::default());
        });
    }

    /// Cancel, or Close once it is sent.
    pub fn close_ask(self, at: &GroupAt) {
        let ui = self.social.join;
        if ui.note_opened.with(|o| o.as_ref() == Some(at)) {
            ui.note_opened.set(None);
        }
        ui.notes.update(|notes| {
            notes.remove(at);
        });
    }

    /// The note's text as typed.
    pub fn type_ask(self, at: &GroupAt, text: String) {
        self.social.join.notes.update(|notes| {
            if let Some(note) = notes.get_mut(at) {
                note.typed(text);
            }
        });
    }

    /// Send: ask to join with what is written, if anything is.
    pub fn send_ask(self, at: &GroupAt) {
        let ui = self.social.join;
        let Some(note) = ui.notes.with(|n| n.get(at).cloned()) else {
            return;
        };
        ui.notes.update(|notes| {
            if let Some(note) = notes.get_mut(at) {
                note.trouble = None;
            }
        });
        let asked = at.clone();
        let failed = move |why: String| self.ask_failed(&asked, why);
        self.join_saying(at, note.message(), failed);
    }

    /// Asking to join did not work: said in the note where it can be seen,
    /// and by the window when it was closed or is out of sight.
    fn ask_failed(self, at: &GroupAt, why: String) {
        let listed = self.social.join.note_refused(at, &why);
        if !listed || self.view.get() != View::Social || !browsing(self) {
            self.say_trouble(why);
        }
    }
}

impl JoinUi {
    /// Say in the note under `at` why asking did not work. Whether the
    /// note is there to be read: still open, and not filtered out.
    fn note_refused(self, at: &GroupAt, why: &str) -> bool {
        let mut open = false;
        self.notes.update(|notes| {
            if let Some(note) = notes.get_mut(at) {
                note.trouble = Some(why.to_owned());
                open = true;
            }
        });
        let shown = self.groups.with(|groups| {
            self.filter
                .with(|f| filtered(groups.as_deref().unwrap_or_default(), f))
        });
        open && shown.iter().any(|g| at.is(&g.account, &g.uri))
    }
}

#[cfg(test)]
mod tests {
    use postrinch_commands::{SocialDirectoryGroup, SocialGroupStanding};

    use super::*;

    #[test]
    fn nothing_written_is_no_message() {
        let mut note = AskNote::default();
        assert_eq!(note.message(), None);
        note.typed(" \n ".into());
        assert_eq!(note.message(), None);
        note.typed(" Hello.\n".into());
        assert_eq!(note.message().as_deref(), Some("Hello."));
    }

    #[test]
    fn a_change_puts_the_refusal_away() {
        let mut note = AskNote {
            text: "Hello".into(),
            trouble: Some("far.example refused: too long".into()),
        };
        note.typed("Hi".into());
        assert_eq!(note.trouble, None);
    }

    #[test]
    fn a_refusal_is_the_notes_to_say_only_while_it_can_be_read() {
        let ui = JoinUi::new();
        let group = SocialDirectoryGroup {
            account: "ada@home.example".into(),
            uri: "https://far.example/api/groups/g1".into(),
            name: "Tape Loops".into(),
            standing: SocialGroupStanding::Outside {
                policy: Some("request".into()),
            },
            group: None,
            channels: Vec::new(),
        };
        let at = GroupAt::of(&group);
        ui.groups.set(Some(vec![group]));
        assert!(!ui.note_refused(&at, "no"), "closed, so the window says it");
        assert!(ui.notes.with(|n| n.is_empty()), "and it stays closed");

        ui.notes.update(|n| {
            n.insert(at.clone(), AskNote::default());
        });
        assert!(ui.note_refused(&at, "no"));
        let trouble = ui.notes.with(|n| n[&at].trouble.clone());
        assert_eq!(trouble.as_deref(), Some("no"));

        ui.filter.set("another".into());
        assert!(!ui.note_refused(&at, "no"), "filtered out");
    }
}
