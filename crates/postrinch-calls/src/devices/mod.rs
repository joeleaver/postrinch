//! The devices a call uses: microphones, cameras and speakers.
//!
//! - [`list`] gives what is plugged in now, and [`on_devices_changed`] says
//!   when to list again.
//! - [`Microphone::open`] opens one with the voice processing a call wants
//!   (echo cancellation, noise suppression and gain control), and
//!   [`Microphone::on_level`] feeds a meter.
//! - [`Camera::open`] opens one; its track shows in a `MediaView`.
//! - [`set_speaker`] chooses where the call's sound plays.
//! - A device that will not open says why as a [`DeviceProblem`], which the
//!   window words.
//! - [`DeviceChoice`] is what the person chose, remembered for next time.

mod choice;
mod level;
mod open;
mod problem;

pub use choice::DeviceChoice;
pub use level::{LevelMeter, lit};
pub use open::{Camera, Microphone, list, on_devices_changed, set_speaker};
pub use problem::DeviceProblem;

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
}

/// What is plugged in, by kind.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DeviceLists {
    pub microphones: Vec<Device>,
    pub cameras: Vec<Device>,
    pub speakers: Vec<Device>,
}

/// The device to use from `devices`: the one remembered, while it is
/// plugged in, else the first the system lists (its default comes first,
/// where it names one). `None` when there is none.
pub fn pick<'a>(remembered: Option<&str>, devices: &'a [Device]) -> Option<&'a Device> {
    remembered
        .and_then(|id| devices.iter().find(|d| d.id == id))
        .or_else(|| devices.first())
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
    fn the_remembered_device_is_picked_while_it_is_plugged_in() {
        let devices = [device("a"), device("b")];
        assert_eq!(pick(Some("b"), &devices), Some(&devices[1]));
        assert_eq!(pick(Some("gone"), &devices), Some(&devices[0]));
        assert_eq!(pick(None, &devices), Some(&devices[0]));
        assert_eq!(pick(Some("a"), &[]), None);
    }

    #[test]
    fn an_unnamed_device_is_named_by_its_id() {
        let named = Device::from_info(DeviceInfo {
            id: "hw:1".into(),
            name: " USB mic ".into(),
        });
        assert_eq!(named.name, "USB mic");
        let unnamed = Device::from_info(DeviceInfo {
            id: "hw:2".into(),
            name: "  ".into(),
        });
        assert_eq!(unnamed.name, "hw:2");
    }
}
