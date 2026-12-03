//! Preview, after the authoring mockup's "Preview": the article or memo
//! being written shown as readers will see it in its place, by the same
//! reader (ui/social_reader_post.rs) from the draft made the message it
//! will be (social_post_draft.rs). Its files not yet uploaded show from
//! their bytes here. "Back to editing" returns to the editor as it was.

use postrinch_commands::SocialPlaceInfo;

use crate::social_reader_load::preview_of;
use crate::social_said::said_command;
use crate::social_stream_load::place_label;
use crate::social_writer::Writer;
use crate::social_writer_places::info_of;
use crate::state::State;

impl State {
    /// Preview: the draft as it is now, as readers will see it. It needs
    /// to know where it goes, as Publish does.
    pub fn preview_post(self) {
        let writer = self.social.writer;
        let Some(commands) = crate::actions::commands() else {
            return;
        };
        let Some(draft) = writer.draft_now() else {
            return;
        };
        let Some(to) = writer.to.get() else {
            writer.error.set(Some("Choose where it goes first.".into()));
            writer.picking.set(true);
            return;
        };
        let place = info_of(&writer.known_places(self), &to)
            .map(place_label)
            .unwrap_or_default();
        match preview_of(&commands, &draft, place) {
            Ok(shown) => {
                writer.error.set(None);
                writer.preview.set(shown);
            }
            Err(e) => writer.error.set(Some(said_command(&e))),
        }
    }
}

impl Writer {
    /// "Back to editing".
    pub fn back_to_editing(self) {
        self.preview.set(None);
    }

    /// The places it may know where it goes among: every place of every
    /// account once loaded, and until then the open view's.
    pub fn known_places(self, state: State) -> Vec<SocialPlaceInfo> {
        let all = self.places.get();
        if all.is_empty() {
            state.social.open_places()
        } else {
            all
        }
    }
}
