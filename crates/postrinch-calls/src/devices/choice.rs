//! What the person chose for calls, remembered for the next one.

use serde::{Deserialize, Serialize};

/// The devices chosen, and whether a call is joined with the microphone
/// and the camera on. A device left `None` is the system's default
/// ([`Picked::SystemDefault`](super::Picked::SystemDefault)). The window
/// keeps it in its settings file; each field reads its default when
/// missing, so an older file still reads.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DeviceChoice {
    /// The microphone's id; `None`: the system default.
    pub microphone: Option<String>,
    /// The camera's id; `None`: the system default.
    pub camera: Option<String>,
    /// The speaker's id; `None`: the system default.
    pub speaker: Option<String>,
    /// Join with the microphone on. Off is joining listening only.
    pub microphone_on: bool,
    /// Join with the camera on.
    pub camera_on: bool,
}

impl Default for DeviceChoice {
    /// Nothing chosen yet: the system defaults, microphone and camera on,
    /// as the getting-ready screen first shows them.
    fn default() -> Self {
        Self {
            microphone: None,
            camera: None,
            speaker: None,
            microphone_on: true,
            camera_on: true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_choice_reads_back_as_it_was_saved() {
        let choice = DeviceChoice {
            microphone: Some("mic-2".into()),
            camera: None,
            speaker: Some("out-1".into()),
            microphone_on: false,
            camera_on: true,
        };
        let saved = serde_json::to_string(&choice).unwrap();
        assert_eq!(
            serde_json::from_str::<DeviceChoice>(&saved).unwrap(),
            choice
        );
    }

    #[test]
    fn what_is_missing_reads_as_the_default() {
        let read: DeviceChoice = serde_json::from_str(r#"{"camera":"cam-1"}"#).unwrap();
        assert_eq!(
            read,
            DeviceChoice {
                camera: Some("cam-1".into()),
                ..DeviceChoice::default()
            }
        );
        assert!(read.microphone_on && read.camera_on);
    }
}
