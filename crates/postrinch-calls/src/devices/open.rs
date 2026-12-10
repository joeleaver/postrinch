//! The devices themselves, through rinch-rtc: listing, opening, and
//! choosing where sound plays.

use std::rc::Rc;

use rinch_rtc::media::{
    self, AudioProcessing, CameraOptions, LocalTrack, MediaTrack, MicrophoneOptions,
    VideoSourceOptions, VideoSourceWriter,
};

use super::ended::Ended;
use super::{Device, DeviceLists, DeviceProblem, LevelMeter};

/// What is plugged in now. Listing opens no device. The system's default
/// is not among them: it is [`Picked::SystemDefault`](super::Picked::SystemDefault).
pub async fn list() -> DeviceLists {
    DeviceLists {
        microphones: Device::from_infos(media::audio_inputs().await),
        cameras: Device::from_infos(media::video_inputs().await),
        speakers: Device::from_infos(media::audio_outputs().await),
    }
}

/// Call `changed` when a microphone, camera or speaker is plugged in or
/// taken out: the moment to [`list`] again. It is kept until the component
/// that registered it unmounts.
pub fn on_devices_changed(changed: impl FnMut() + 'static) {
    media::on_devices_changed(changed);
}

/// Call `lost` with the speaker's id when the one chosen with
/// [`set_speaker`] goes away (taken out, or its sound stopped). By then the
/// call's sound plays on the system default, and stays there until a
/// speaker is chosen again. Kept until the component that registered it
/// unmounts.
pub fn on_speaker_lost(lost: impl FnMut(String) + 'static) {
    media::on_audio_output_lost(lost);
}

/// Play the call's sound on speaker `id`, or on the system default with
/// `None`. It applies to all of the call's sound, now and later.
pub async fn set_speaker(id: Option<&str>) -> Result<(), DeviceProblem> {
    media::set_audio_output(id)
        .await
        .map_err(DeviceProblem::from)
}

/// An open microphone. The device is released when the last clone drops.
#[derive(Clone, Debug)]
pub struct Microphone {
    track: LocalTrack,
    ended: Rc<Ended>,
}

impl Microphone {
    /// Open microphone `id` (`None`: the system's default) with echo
    /// cancellation, noise suppression and gain control on, as a call
    /// wants: the far side's voice from this computer's speaker is taken
    /// out of what it sends, and so are fans and hum.
    pub async fn open(id: Option<&str>) -> Result<Self, DeviceProblem> {
        let options = MicrophoneOptions {
            device: id.map(str::to_owned),
            processing: AudioProcessing::ON,
        };
        let track = LocalTrack::microphone(options).await?;
        let ended = Ended::follow(&track);
        Ok(Self { track, ended })
    }

    /// Call `level` with the microphone's level for a meter, 0 to 1
    /// ([`LevelMeter`]), about 20 times a second, measured on what it
    /// sends: off, it reads quiet. Kept until the component that
    /// registered it unmounts or the microphone closes.
    pub fn on_level(&self, mut level: impl FnMut(f32) + 'static) {
        let mut meter = LevelMeter::new();
        self.track.on_level(move |l| level(meter.feed(l.dbov)));
    }

    /// On, or off: off sends silence and keeps the device open, so turning
    /// it on again is instant.
    pub fn set_on(&self, on: bool) {
        self.track.set_enabled(on);
    }

    /// Whether it is on.
    pub fn is_on(&self) -> bool {
        self.track.enabled()
    }

    /// Call `ended` if the microphone goes away (unplugged). Each
    /// registered on it, through any clone, is called, while the
    /// component that registered it is mounted.
    pub fn on_ended(&self, ended: impl FnMut() + 'static) {
        self.ended.add(ended);
    }

    /// Whether it went away already: an `on_ended` registered now would
    /// not be called.
    pub fn ended(&self) -> bool {
        self.track.ended()
    }

    /// Its track, to send in a call. To hear the device go, use
    /// [`Self::on_ended`], never the track's own `on_ended`: rinch-rtc keeps
    /// one slot there, and the fan-out to every follower holds it.
    pub fn track(&self) -> &LocalTrack {
        &self.track
    }
}

/// An open camera. The device is released (its light goes out) when the
/// last clone drops.
#[derive(Clone, Debug)]
pub struct Camera {
    track: LocalTrack,
    ended: Rc<Ended>,
}

impl Camera {
    /// Open camera `id` (`None`: the system's default, its first camera)
    /// at 640×480,
    /// 30 frames a second.
    pub async fn open(id: Option<&str>) -> Result<Self, DeviceProblem> {
        let options = CameraOptions {
            device: id.map(str::to_owned),
            ..CameraOptions::default()
        };
        let track = LocalTrack::camera(options).await?;
        let ended = Ended::follow(&track);
        Ok(Self { track, ended })
    }

    /// A camera whose pictures Postrinch draws itself, `options` in size
    /// and rate, fed through the returned writer: one with no device
    /// behind it, sent as a camera is.
    pub fn drawn(options: VideoSourceOptions) -> Result<(Self, VideoSourceWriter), DeviceProblem> {
        let (track, writer) = LocalTrack::video_source(options)?;
        let ended = Ended::follow(&track);
        Ok((Self { track, ended }, writer))
    }

    /// Call `ended` if the camera goes away (unplugged). Each registered
    /// on it, through any clone, is called, while the component that
    /// registered it is mounted.
    pub fn on_ended(&self, ended: impl FnMut() + 'static) {
        self.ended.add(ended);
    }

    /// Its track, to send in a call. To hear the device go, use
    /// [`Self::on_ended`], never the track's own `on_ended`: rinch-rtc keeps
    /// one slot there, and the fan-out to every follower holds it.
    pub fn track(&self) -> &LocalTrack {
        &self.track
    }

    /// What a [`MediaView`](rinch_rtc::media::MediaView) shows it with.
    pub fn view(&self) -> MediaTrack {
        MediaTrack::Local(self.track.clone())
    }

    /// Its track's id: the same for every clone, and for no other camera
    /// opened in this run.
    pub fn id(&self) -> String {
        self.track.id()
    }
}

/// The same camera opened once: clones of one open are equal.
impl PartialEq for Camera {
    fn eq(&self, other: &Self) -> bool {
        self.id() == other.id()
    }
}
