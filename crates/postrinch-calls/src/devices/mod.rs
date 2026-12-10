//! The devices a call uses: microphones, cameras and speakers, and a
//! shared screen.
//!
//! - [`list`] gives what is plugged in now, and [`on_devices_changed`] says
//!   when to list again.
//! - [`pick`] says which device to use: the one the person chose, or the
//!   system's default ([`Picked`]), which a picker offers first.
//! - [`Microphone::open`] opens one with the voice processing a call wants
//!   (echo cancellation, noise suppression and gain control), and
//!   [`Microphone::on_level`] feeds a meter.
//! - [`Camera::open`] opens one; its track shows in a `MediaView`.
//! - [`Screen::open`] shares a screen or window the system's picker
//!   chooses (Linux for now: [`Screen::SUPPORTED`]).
//! - [`Microphone::on_ended`], [`Camera::on_ended`] and
//!   [`Screen::on_ended`] tell everyone
//!   following an open device that it went away (unplugged), however
//!   many follow it: rinch-rtc itself tells only the last.
//! - [`set_speaker`] chooses where the call's sound plays, and
//!   [`on_speaker_lost`] says when the one chosen went away.
//! - A device that will not open says why as a [`DeviceProblem`], which the
//!   window words.
//! - [`DeviceChoice`] is what the person chose, remembered for next time.

mod choice;
mod ended;
mod level;
mod open;
mod problem;
mod screen;

pub use choice::DeviceChoice;
pub use level::{LevelMeter, lit};
pub use open::{Camera, Microphone, list, on_devices_changed, on_speaker_lost, set_speaker};
pub use problem::DeviceProblem;
pub use screen::Screen;

/// A microphone, camera or speaker, as a picker offers it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Device {
    /// What opens it: the system's id, kept in [`DeviceChoice`].
    pub id: String,
    /// What the system calls it.
    pub name: String,
}

impl Device {
    /// A device as rinch-rtc lists it; one the system leaves unnamed is
    /// named by its id, so a picker never shows an empty line.
    pub fn from_info(info: rinch_rtc::media::DeviceInfo) -> Self {
        let name = match info.name.trim() {
            "" => info.id.clone(),
            name => name.to_owned(),
        };
        Self { id: info.id, name }
    }

    /// The devices of a list from rinch-rtc, less the entries that stand
    /// for the system's default rather than a device: a picker offers that
    /// as [`Picked::SystemDefault`], and would show two defaults.
    pub fn from_infos(infos: Vec<rinch_rtc::media::DeviceInfo>) -> Vec<Self> {
        infos
            .into_iter()
            .filter(|info| !SYSTEM_DEFAULT_IDS.contains(&info.id.as_str()))
            .map(Self::from_info)
            .collect()
    }
}

/// The ids under which the system's default is listed as if it were a
/// device. Where a sound server runs, rinch lists its sinks and sources,
/// and flags the real default device ([`DeviceInfo::is_default`]), which
/// stays a device a person may pin. But on Linux, when rinch falls back to
/// ALSA with the server's ALSA plugin installed, it lists the server's
/// default as "System Default", id `pulse`, and with no server ALSA's own
/// default PCM is listed as `default`. Opening with `None` uses the same.
///
/// [`DeviceInfo::is_default`]: rinch_rtc::media::DeviceInfo::is_default
const SYSTEM_DEFAULT_IDS: [&str; 2] = ["pulse", "default"];

/// What is plugged in, by kind.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DeviceLists {
    pub microphones: Vec<Device>,
    pub cameras: Vec<Device>,
    pub speakers: Vec<Device>,
}

/// The device to use, as a picker shows it chosen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Picked<'a> {
    /// The system's default: the one set in its sound settings (on Linux,
    /// PulseAudio's or PipeWire's), and for cameras the first it has. It
    /// follows the system: a new default is used the next time it opens.
    /// It is an entry of its own, apart from the device that is the
    /// default now (which a person may pin, and which stops being used
    /// when the system's default moves).
    SystemDefault,
    /// A device the person chose, plugged in now.
    Device(&'a Device),
}

impl<'a> Picked<'a> {
    /// What opens it, as [`Microphone::open`], [`Camera::open`] and
    /// [`set_speaker`] take it: the device's id, or `None` for the system
    /// default.
    pub fn id(self) -> Option<&'a str> {
        match self {
            Picked::SystemDefault => None,
            Picked::Device(device) => Some(&device.id),
        }
    }
}

/// The device to use from `devices`: the one remembered while it is
/// plugged in, else the system's default (nothing remembered, or the one
/// remembered taken out: it is used again when it is back).
pub fn pick<'a>(remembered: Option<&str>, devices: &'a [Device]) -> Picked<'a> {
    remembered
        .and_then(|id| devices.iter().find(|d| d.id == id))
        .map_or(Picked::SystemDefault, Picked::Device)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rinch_rtc::media::DeviceInfo;

    fn device(id: &str) -> Device {
        Device {
            id: id.into(),
            name: format!("Device {id}"),
        }
    }

    #[test]
    fn nothing_remembered_picks_the_system_default() {
        let devices = [device("a"), device("b")];
        assert_eq!(pick(None, &devices), Picked::SystemDefault);
        assert_eq!(pick(None, &[]), Picked::SystemDefault);
        assert_eq!(pick(None, &devices).id(), None);
    }

    #[test]
    fn the_remembered_device_is_picked_while_it_is_plugged_in() {
        let devices = [device("a"), device("b")];
        assert_eq!(pick(Some("b"), &devices), Picked::Device(&devices[1]));
        assert_eq!(pick(Some("b"), &devices).id(), Some("b"));
    }

    #[test]
    fn a_remembered_device_taken_out_picks_the_system_default() {
        let devices = [device("a"), device("b")];
        assert_eq!(pick(Some("gone"), &devices), Picked::SystemDefault);
        assert_eq!(pick(Some("a"), &[]), Picked::SystemDefault);
    }

    #[test]
    fn the_system_default_is_not_listed_as_a_device() {
        let info = |id: &str, name: &str| DeviceInfo {
            id: id.into(),
            name: name.into(),
            is_default: id == "pulse",
        };
        let devices = Device::from_infos(vec![
            info("pulse", "System Default"),
            info("default:CARD=Webcam", "NexiGo N60 FHD Webcam"),
            info("default", "Default ALSA Output"),
            info("{0.0.1.00000000}.{f0e1}", "Headset"),
        ]);
        let ids: Vec<&str> = devices.iter().map(|d| d.id.as_str()).collect();
        assert_eq!(ids, ["default:CARD=Webcam", "{0.0.1.00000000}.{f0e1}"]);
    }

    #[test]
    fn an_unnamed_device_is_named_by_its_id() {
        let named = Device::from_info(DeviceInfo {
            id: "hw:1".into(),
            name: " USB mic ".into(),
            is_default: true,
        });
        assert_eq!(named.name, "USB mic");
        let unnamed = Device::from_info(DeviceInfo {
            id: "hw:2".into(),
            name: "  ".into(),
            is_default: false,
        });
        assert_eq!(unnamed.name, "hw:2");
    }
}
