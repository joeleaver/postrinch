//! Why a device would not open, in the terms the window words.

use rinch_rtc::media::MediaError;

/// Why a microphone, camera or speaker can't be used. The window says
/// each where the device is chosen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeviceProblem {
    /// The system, or the person, refused Postrinch the device.
    Refused,
    /// There is no such device: none plugged in, or the one chosen went
    /// away.
    Missing,
    /// Another program has it.
    InUse,
    /// It hadn't opened after as long as is waited for one.
    TimedOut,
    /// It failed to open for another reason, given for the log.
    Failed(String),
}

impl From<MediaError> for DeviceProblem {
    fn from(e: MediaError) -> Self {
        match e {
            MediaError::PermissionDenied => Self::Refused,
            MediaError::DeviceNotFound(_) => Self::Missing,
            MediaError::DeviceInUse => Self::InUse,
            other => Self::Failed(other.to_string()),
        }
    }
}

impl std::fmt::Display for DeviceProblem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Refused => write!(f, "not allowed"),
            Self::Missing => write!(f, "not found"),
            Self::InUse => write!(f, "in use by another program"),
            Self::TimedOut => write!(f, "didn't open in time"),
            Self::Failed(why) => write!(f, "failed: {why}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn media_errors_become_problems() {
        assert_eq!(
            DeviceProblem::from(MediaError::PermissionDenied),
            DeviceProblem::Refused
        );
        assert_eq!(
            DeviceProblem::from(MediaError::DeviceNotFound("cam-9".into())),
            DeviceProblem::Missing
        );
        assert_eq!(
            DeviceProblem::from(MediaError::DeviceInUse),
            DeviceProblem::InUse
        );
        assert_eq!(
            DeviceProblem::from(MediaError::NotSupported("no camera API".into())),
            DeviceProblem::Failed("not supported: no camera API".into())
        );
        assert_eq!(
            DeviceProblem::from(MediaError::Backend("stream broke".into())),
            DeviceProblem::Failed("stream broke".into())
        );
    }
}
