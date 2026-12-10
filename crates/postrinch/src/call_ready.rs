//! Getting ready for a call, after the calls mockup's "Getting ready"
//! (`design/mockups/ofscp-calls.html`, states ready, readyStart and
//! readyBad): what the screen shows, as signals.
//!
//! [`Ready`] is filled from the real devices by
//! `call_ready_devices::drive`, and read by the view
//! (`ui::call_ready`). The view reads nothing else, so a test fills a
//! `Ready` by hand to show it in any state, with no device.

use std::rc::Rc;

use postrinch_calls::{Camera, DeviceChoice, DeviceLists, DeviceProblem, Microphone, Picked, pick};
use rinch::prelude::*;

/// Where a device stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    /// Not listed or not open yet.
    Starting,
    /// Open and working.
    Open,
    /// Turned off by the person (the camera: it is closed then).
    Off,
    /// It would not open, or there is none.
    Problem(DeviceProblem),
}

/// The getting-ready screen's state. `Copy`: signals all.
#[derive(Clone, Copy)]
pub struct Ready {
    /// The devices plugged in.
    pub lists: Signal<DeviceLists>,
    /// What the person chose: devices, and microphone and camera on.
    pub choice: Signal<DeviceChoice>,
    pub microphone: Signal<Status>,
    pub camera: Signal<Status>,
    pub speaker: Signal<Status>,
    /// The microphone's level for the meter, 0 to 1.
    pub level: Signal<f32>,
    /// The speaker chosen that went away (`postrinch_calls::on_speaker_lost`)
    /// while it is still listed: the call plays on the system default
    /// then, and the picker says so until a speaker is chosen, or the lost
    /// one is taken out (it is used again when it is back).
    pub lost_speaker: Signal<Option<String>>,
    /// The microphone, while open: carried into the call.
    pub opened_microphone: Signal<Option<Microphone>>,
    /// The camera, while open: the preview shows it, and it is carried
    /// into the call.
    pub opened_camera: Signal<Option<Camera>>,
}

/// What Join (or Start call) hands on: the devices as they are open, and
/// the choice, whose `microphone_on` and `camera_on` say how to join.
#[derive(Clone, Debug)]
pub struct Joining {
    pub microphone: Option<Microphone>,
    pub camera: Option<Camera>,
    pub choice: DeviceChoice,
}

/// What Join does; the call screen gives it.
pub type OnJoin = Rc<dyn Fn(Joining)>;

/// What the line over the screen says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Heading {
    /// A call is on: who is in it, by name.
    InCall(Vec<String>),
    /// Nobody is: a call starts in the channel named here.
    Start(String),
    /// A private conversation's call, which rings the person named here.
    Call(String),
}

impl Heading {
    /// The words: "Mira, Tomás and Ada are in the call", or "Start a call
    /// in standup".
    pub fn text(&self) -> String {
        match self {
            Heading::InCall(names) => in_the_call(names),
            Heading::Start(channel) => format!("Start a call in {channel}"),
            Heading::Call(person) => format!("Call {person}"),
        }
    }

    /// The button that goes on: Join a call that is on, or Start call.
    pub fn go(&self) -> &'static str {
        match self {
            Heading::InCall(_) => "Join",
            Heading::Start(_) => "Start call",
            Heading::Call(_) => "Call",
        }
    }
}

/// The most people named before "and N others".
const NAMED: usize = 3;

/// "Ada is in the call", "Mira and Ada are in the call", "Mira, Tomás
/// and Ada are in the call", "Mira, Tomás, Ada and 2 others are in the
/// call".
fn in_the_call(names: &[String]) -> String {
    let n = names.len();
    let listed = match n {
        0 => return "Someone is in the call".into(),
        1 => return format!("{} is in the call", names[0]),
        _ if n <= NAMED => {
            let (last, rest) = names.split_last().expect("two or more");
            format!("{} and {last}", rest.join(", "))
        }
        _ => {
            let others = n - NAMED;
            let others = if others == 1 {
                "1 other".to_owned()
            } else {
                format!("{others} others")
            };
            format!("{} and {others}", names[..NAMED].join(", "))
        }
    };
    format!("{listed} are in the call")
}

impl Ready {
    /// Nothing listed or open yet, the choice as last remembered.
    pub fn new(choice: DeviceChoice) -> Self {
        Self {
            lists: Signal::new(DeviceLists::default()),
            choice: Signal::new(choice),
            microphone: Signal::new(Status::Starting),
            camera: Signal::new(Status::Starting),
            speaker: Signal::new(Status::Starting),
            level: Signal::new(0.0),
            lost_speaker: Signal::new(None),
            opened_microphone: Signal::new(None),
            opened_camera: Signal::new(None),
        }
    }

    /// Use microphone `id`, or the system default with `None`.
    /// Likewise the camera and the speaker.
    pub fn choose_microphone(self, id: Option<String>) {
        self.choice.update(|c| c.microphone = id);
    }

    pub fn choose_camera(self, id: Option<String>) {
        self.choice.update(|c| c.camera = id);
    }

    pub fn choose_speaker(self, id: Option<String>) {
        self.lost_speaker.set(None);
        self.choice.update(|c| c.speaker = id);
    }

    /// The devices plugged in now. A lost speaker that is gone from them
    /// is forgotten, so it is used again when it is back.
    pub fn set_lists(self, lists: DeviceLists) {
        let lost = self.lost_speaker.get();
        if let Some(lost) = lost
            && !lists.speakers.iter().any(|d| d.id == lost)
        {
            self.lost_speaker.set(None);
        }
        self.lists.set(lists);
    }

    /// The speaker `id` went away, and the call plays on the system
    /// default.
    pub fn speaker_lost(self, id: String) {
        self.lost_speaker.set(Some(id));
    }

    /// Join with the microphone on, or listening only.
    pub fn toggle_microphone(self) {
        self.choice.update(|c| c.microphone_on = !c.microphone_on);
    }

    /// Join with the camera on, or off.
    pub fn toggle_camera(self) {
        self.choice.update(|c| c.camera_on = !c.camera_on);
    }

    /// The microphone in use, as its picker shows it and it opens: the
    /// one chosen while it is plugged in, else `None`, the system default
    /// (`postrinch_calls::pick`). Likewise [`camera_id`](Self::camera_id)
    /// and [`speaker_id`](Self::speaker_id).
    pub fn microphone_id(self) -> Option<String> {
        let chosen = self.choice.with(|c| c.microphone.clone());
        self.lists
            .with(|l| owned(pick(chosen.as_deref(), &l.microphones)))
    }

    pub fn camera_id(self) -> Option<String> {
        let chosen = self.choice.with(|c| c.camera.clone());
        self.lists
            .with(|l| owned(pick(chosen.as_deref(), &l.cameras)))
    }

    /// The speaker in use: the system default, too, while the one chosen
    /// is lost.
    pub fn speaker_id(self) -> Option<String> {
        let chosen = self.choice.with(|c| c.speaker.clone());
        let id = self
            .lists
            .with(|l| owned(pick(chosen.as_deref(), &l.speakers)));
        let lost = self.lost_speaker.get();
        id.filter(|id| lost.as_ref() != Some(id))
    }

    /// Whether Join goes now: not while the microphone one joins with is
    /// still starting, or the call would be joined with none to be heard
    /// through. One that won't open doesn't hold it: the call is joined
    /// listening only.
    pub fn may_join(self) -> bool {
        !(self.choice.with(|c| c.microphone_on) && self.microphone.get() == Status::Starting)
    }

    /// What Join hands on now.
    pub fn joining(self) -> Joining {
        Joining {
            microphone: self.opened_microphone.get(),
            camera: self.opened_camera.get(),
            choice: self.choice.get(),
        }
    }
}

/// The id `picked` opens with: `None` for the system default.
fn owned(picked: Picked) -> Option<String> {
    picked.id().map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;
    use postrinch_calls::Device;

    fn names(n: &[&str]) -> Heading {
        Heading::InCall(n.iter().map(|s| s.to_string()).collect())
    }

    #[test]
    fn the_heading_names_who_is_in_the_call() {
        assert_eq!(names(&["Ada"]).text(), "Ada is in the call");
        assert_eq!(
            names(&["Mira", "Ada"]).text(),
            "Mira and Ada are in the call"
        );
        assert_eq!(
            names(&["Mira", "Tomás", "Ada"]).text(),
            "Mira, Tomás and Ada are in the call"
        );
        assert_eq!(
            names(&["Mira", "Tomás", "Ada", "Kenji"]).text(),
            "Mira, Tomás, Ada and 1 other are in the call"
        );
        assert_eq!(
            names(&["Mira", "Tomás", "Ada", "Kenji", "Lu"]).text(),
            "Mira, Tomás, Ada and 2 others are in the call"
        );
        assert_eq!(names(&[]).text(), "Someone is in the call");
        assert_eq!(names(&["Ada"]).go(), "Join");
    }

    #[test]
    fn a_quiet_channel_starts_a_call() {
        let heading = Heading::Start("standup".into());
        assert_eq!(heading.text(), "Start a call in standup");
        assert_eq!(heading.go(), "Start call");
    }

    #[test]
    fn a_private_conversation_calls_its_person() {
        let heading = Heading::Call("Mira".into());
        assert_eq!(heading.text(), "Call Mira");
        assert_eq!(heading.go(), "Call");
    }

    fn device(id: &str) -> Device {
        Device {
            id: id.into(),
            name: id.into(),
        }
    }

    #[test]
    fn the_device_in_use_is_the_one_chosen_while_it_is_listed() {
        let ready = Ready::new(DeviceChoice {
            microphone: Some("mic-b".into()),
            ..DeviceChoice::default()
        });
        assert_eq!(ready.microphone_id(), None, "nothing listed yet");
        ready.set_lists(DeviceLists {
            microphones: vec![device("mic-a"), device("mic-b")],
            cameras: vec![device("cam-a")],
            speakers: Vec::new(),
        });
        assert_eq!(ready.microphone_id().as_deref(), Some("mic-b"));
        assert_eq!(ready.camera_id(), None, "nothing chosen: the default");
        assert_eq!(ready.speaker_id(), None);
        ready.choose_microphone(Some("mic-gone".into()));
        assert_eq!(ready.microphone_id(), None, "taken out: the default");
        ready.choose_microphone(Some("mic-a".into()));
        ready.choose_microphone(None);
        assert_eq!(ready.microphone_id(), None, "the default chosen");
        assert!(!ready.may_join(), "the microphone is still starting");
        ready
            .microphone
            .set(Status::Problem(DeviceProblem::Missing));
        assert!(ready.may_join(), "with none, listening only");
        ready.microphone.set(Status::Starting);
        ready.toggle_microphone();
        assert!(ready.may_join(), "joining with it off");
        ready.toggle_camera();
        let joining = ready.joining();
        assert!(!joining.choice.microphone_on && !joining.choice.camera_on);
        assert!(joining.microphone.is_none() && joining.camera.is_none());
    }

    #[test]
    fn a_lost_speaker_plays_on_the_default_until_it_is_back_or_chosen() {
        let ready = Ready::new(DeviceChoice {
            speaker: Some("out-b".into()),
            ..DeviceChoice::default()
        });
        let plugged = |speakers: &[&str]| DeviceLists {
            speakers: speakers.iter().map(|id| device(id)).collect(),
            ..DeviceLists::default()
        };
        ready.set_lists(plugged(&["out-a", "out-b"]));
        assert_eq!(ready.speaker_id().as_deref(), Some("out-b"));

        // Its sound stopped while it is still listed.
        ready.speaker_lost("out-b".into());
        assert_eq!(ready.speaker_id(), None);
        ready.set_lists(plugged(&["out-a", "out-b"]));
        assert_eq!(ready.speaker_id(), None, "still lost while listed");
        ready.choose_speaker(Some("out-b".into()));
        assert_eq!(ready.speaker_id().as_deref(), Some("out-b"), "chosen again");

        // Taken out, then plugged in again.
        ready.speaker_lost("out-b".into());
        ready.set_lists(plugged(&["out-a"]));
        assert_eq!(ready.speaker_id(), None);
        ready.set_lists(plugged(&["out-a", "out-b"]));
        assert_eq!(ready.speaker_id().as_deref(), Some("out-b"), "back");
        assert_eq!(ready.choice.get().speaker.as_deref(), Some("out-b"));
    }
}
