//! The window's call, as signals: the place getting ready for one, the
//! call one is in and how its stage is laid out, what the places shown
//! say about calls, and how the last call ended in each place.
//!
//! What fills them from the engine and the devices is `call_join.rs`; the
//! screens (`ui::social_call`, `ui::call_screen`) only read them and hand
//! what the person does to [`crate::call_join::act`]. A test fills them by
//! hand to show any state with no call behind it.

use std::collections::{HashMap, HashSet};

use postrinch_calls::{DeviceChoice, DeviceLists};
use postrinch_store::PlaceRef;
use rinch::prelude::*;

use crate::call_stage::{Choices, Layout, Seen};

/// The call one is in, or joining.
#[derive(Debug, Clone, PartialEq)]
pub struct Live {
    /// Its place: a call channel, or a private conversation.
    pub place: PlaceRef,
    /// A private conversation's call, which rings the other person.
    pub direct: bool,
    /// When it started, for its clock; `None` until it is joined.
    pub since: Option<jiff::Timestamp>,
    /// Which join it is, so an answer to an earlier one, left before it
    /// came, is not taken for it.
    pub join: u64,
    /// Where it was joined from, for the call card to go back to.
    pub from: Origin,
    /// One's line to it was lost for good, and it is not joined now:
    /// why, or joining it again (`call_rejoin.rs`).
    pub lost: Option<Lost>,
}

/// A call whose connection was lost for good, as the screen says it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lost {
    /// Coming back failed, for this reason: Rejoin tries again.
    Failed(String),
    /// Rejoin was pressed: joining it again.
    Rejoining,
}

/// What the call card says of the call's place, and the view it goes
/// back to: the place's own words are only to hand while its view is
/// loaded, and the card shows in every mode.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Origin {
    /// The Social view the call was joined in.
    pub view: String,
    /// The channel's name, or the other person of a conversation.
    pub name: String,
    /// The channel's group's name.
    pub group: Option<String>,
}

impl Origin {
    /// `place` as the open view lists it, or as its account knows it,
    /// joined in the open view; by its channel id when neither knows it.
    pub fn of(state: crate::state::State, place: &PlaceRef, direct: bool) -> Self {
        Self::known(state, place, direct).unwrap_or_else(|| Self {
            view: rinch::untracked(|| state.social.open.get()),
            name: channel_id(&place.id).unwrap_or(&place.id).to_owned(),
            group: None,
        })
    }

    /// `place` as the open view lists it, else as its account knows it
    /// (a channel the view doesn't list, or Social not open), joined in
    /// the open view; `None` while neither knows it.
    pub fn known(state: crate::state::State, place: &PlaceRef, direct: bool) -> Option<Self> {
        rinch::untracked(|| Self::read(state, place, direct))
    }

    fn read(state: crate::state::State, place: &PlaceRef, direct: bool) -> Option<Self> {
        let listed = (state.social.open_places())
            .into_iter()
            .find(|p| crate::social_ui::is_place(p, place));
        let info = listed.or_else(|| {
            let commands = crate::actions::commands()?;
            (commands.find_social_place(&place.account, &place.id)).ok()?
        })?;
        let name = if direct {
            state.person_name(&place.account, &info.name)
        } else {
            postrinch_model::name_for_window(&info.name)
        };
        Some(Self {
            view: state.social.open.get(),
            name,
            group: (info.group_name).map(|g| postrinch_model::name_for_window(&g)),
        })
    }
}

/// What a place shows of the window's call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Here {
    /// The call one is in, or joining.
    Live,
    /// Getting ready to join or start one.
    Ready,
    /// Neither.
    Nothing,
}

/// The window's call.
#[derive(Clone, Copy)]
pub struct CallUi {
    /// The place getting ready for a call, if one is.
    pub ready: Signal<Option<PlaceRef>>,
    /// Whether each place asked of takes calls: its host hosts calls of
    /// its kind (`Social::call_place`).
    pub takes: Signal<HashMap<PlaceRef, bool>>,
    /// The call one is in, or joining.
    pub live: Signal<Option<Live>>,
    /// The call as it stands, once joined.
    pub view: Signal<Option<Seen>>,
    /// How its stage is laid out besides the call itself.
    pub choices: Signal<Choices>,
    /// The devices plugged in, for the device menus.
    pub devices: Signal<DeviceLists>,
    /// The devices in use.
    pub choice: Signal<DeviceChoice>,
    /// What a moderator's action or the end of the call was refused with.
    pub refused: Signal<Option<String>>,
    /// How the last call one was in ended, by its place.
    pub ended: Signal<HashMap<PlaceRef, String>>,
    /// Calls someone else started in channels heard for everything, as
    /// the last look for notices found them going, newest first
    /// (`call_started.rs`).
    pub started: Signal<Vec<postrinch_commands::CallStarted>>,
    /// Those of them the person said Not now to, or joined, by
    /// [`postrinch_commands::CallStarted::key`]: their card is not shown
    /// again. Only calls still going are kept.
    pub not_now: Signal<HashSet<String>>,
    /// What reaches the devices and the call: the real ones; in a test,
    /// none, with what the screen does kept to look at.
    pub reach: Signal<Reach>,
}

/// What the call's views reach outside the window.
#[derive(Clone, Copy)]
pub struct Reach {
    /// Runs getting ready on devices while it is shown.
    pub devices: fn(crate::state::State, crate::call_ready::Ready),
    /// What the call screen hands what the person does to.
    pub acting: fn(crate::state::State) -> crate::call_act::OnAct,
    /// Asks the host to join a place's call (`call_line.rs`).
    pub join: crate::call_line::JoinCall,
    /// Asks the host to join a place's call again, once one's line to it
    /// was lost (`call_line.rs`).
    pub rejoin: crate::call_line::RejoinCall,
    /// Opens a camera by id (`None`: the system default) for the call.
    pub camera: fn(Option<String>) -> crate::call_line::CameraOpening,
    /// Opens the system's picker to share a screen or window.
    pub screen: fn() -> crate::call_line::ScreenOpening,
    /// Shows a desktop notice of a call started (`call_started.rs`).
    pub notice: fn(crate::call_started::Notice) -> Option<crate::call_started::Closer>,
}

impl Reach {
    /// The devices and the call themselves.
    pub const REAL: Reach = Reach {
        devices: real_devices,
        acting: crate::call_act::acting,
        join: crate::call_line::join_at_host,
        rejoin: crate::call_line::rejoin_at_host,
        camera: crate::call_line::open_camera,
        screen: crate::call_line::open_screen,
        notice: crate::call_started::show_notice,
    };
}

impl CallUi {
    pub fn new() -> Self {
        Self {
            ready: Signal::new(None),
            takes: Signal::new(HashMap::new()),
            live: Signal::new(None),
            view: Signal::new(None),
            choices: Signal::new(Choices::default()),
            devices: Signal::new(DeviceLists::default()),
            choice: Signal::new(DeviceChoice::default()),
            refused: Signal::new(None),
            ended: Signal::new(HashMap::new()),
            started: Signal::new(Vec::new()),
            not_now: Signal::new(HashSet::new()),
            reach: Signal::new(Reach::REAL),
        }
    }

    /// What `place` shows of the window's call.
    pub fn here(self, place: &PlaceRef) -> Here {
        if self
            .live
            .with(|l| l.as_ref().is_some_and(|l| &l.place == place))
        {
            Here::Live
        } else if self.ready.with(|r| r.as_ref() == Some(place)) {
            Here::Ready
        } else {
            Here::Nothing
        }
    }

    /// Whether `place` takes calls: `None` until asked.
    pub fn takes_calls(self, place: &PlaceRef) -> Option<bool> {
        self.takes.with(|t| t.get(place).copied())
    }

    /// Get ready for a call in `place`, forgetting how the last one there
    /// ended.
    pub fn get_ready(self, place: PlaceRef) {
        self.ended.update(|e| {
            e.remove(&place);
        });
        self.ready.set(Some(place));
    }

    /// Whether a call may be got ready for: none is on, and none is
    /// being got ready for anywhere.
    pub fn free(self) -> bool {
        self.live.with(Option::is_none) && self.ready.with(Option::is_none)
    }

    /// Stop getting ready.
    pub fn cancel(self) {
        self.ready.set(None);
    }

    /// How the last call in `place` ended, if it said.
    pub fn ended_in(self, place: &PlaceRef) -> Option<String> {
        self.ended.with(|e| e.get(place).cloned())
    }

    /// Forget how the last call in `place` ended.
    pub fn forget_ended(self, place: &PlaceRef) {
        self.ended.update(|e| {
            e.remove(place);
        });
    }

    /// Pin `key` to the stage, or unpin with `None`.
    pub fn pin(self, key: Option<String>) {
        self.choices.update(|c| c.pinned = key);
    }

    /// Lay the stage out as `layout` from now on.
    pub fn choose_layout(self, layout: Layout) {
        self.choices.update(|c| c.chosen = Some(layout));
    }

    /// How long the call has gone ("16:02"), once it is joined.
    pub fn running(self) -> Option<String> {
        let since = self.live.with(|l| l.as_ref().and_then(|l| l.since))?;
        let went = (crate::dates::now().timestamp() - since).get_seconds();
        Some(crate::call_stage::running(went))
    }

    /// Clear everything of the call one was in.
    pub fn clear(self) {
        self.live.set(None);
        self.view.set(None);
        self.choices.set(Choices::default());
        self.refused.set(None);
    }
}

/// Getting ready on the real devices, remembering each choice.
fn real_devices(state: crate::state::State, ready: crate::call_ready::Ready) {
    crate::call_ready_devices::drive(ready, move |choice| {
        crate::call_ready_devices::remember(state, choice)
    });
}

impl Default for CallUi {
    fn default() -> Self {
        Self::new()
    }
}

/// The call channel `to` names, in the URI of the channel `from` of the
/// same group: `…/groups/<g>/channels/<to>`. `None` if `from` is no
/// channel's URI.
pub fn channel_beside(from: &str, to: &str) -> Option<String> {
    let at = from.rfind("/channels/")?;
    Some(format!("{}/channels/{to}", &from[..at]))
}

/// A channel's own id, the last part of its URI.
pub fn channel_id(uri: &str) -> Option<&str> {
    let at = uri.rfind("/channels/")?;
    let id = &uri[at + "/channels/".len()..];
    (!id.is_empty() && !id.contains('/')).then_some(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(id: &str) -> PlaceRef {
        PlaceRef {
            account: "ada@ofscp.example".into(),
            id: id.into(),
        }
    }

    #[test]
    fn a_place_shows_the_call_in_it_or_getting_ready() {
        let ui = CallUi::new();
        let (standup, general) = (place("standup"), place("general"));
        assert_eq!(ui.here(&standup), Here::Nothing);
        ui.ended.update(|e| {
            e.insert(standup.clone(), "The call ended at 10:40".into());
        });
        ui.get_ready(standup.clone());
        assert_eq!(ui.here(&standup), Here::Ready);
        assert_eq!(ui.ended_in(&standup), None, "getting ready forgets it");
        assert_eq!(ui.here(&general), Here::Nothing);
        ui.live.set(Some(Live {
            place: standup.clone(),
            direct: false,
            since: None,
            join: 1,
            from: Origin::default(),
            lost: None,
        }));
        assert!(!ui.free());
        ui.cancel();
        assert_eq!(ui.here(&standup), Here::Live);
        ui.clear();
        assert_eq!(ui.here(&standup), Here::Nothing);
        assert!(ui.free());
    }

    #[test]
    fn a_move_names_the_channel_beside() {
        let from = "https://a.example/api/groups/g/channels/standup";
        assert_eq!(
            channel_beside(from, "lounge").as_deref(),
            Some("https://a.example/api/groups/g/channels/lounge")
        );
        assert_eq!(channel_id(from), Some("standup"));
        assert_eq!(channel_id("https://a.example/api/dms/d1"), None);
        assert_eq!(channel_beside("https://a.example/api/dms/d1", "x"), None);
    }
}
