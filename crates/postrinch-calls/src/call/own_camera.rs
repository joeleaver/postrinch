//! One's own camera in the call, in §9.5's order: on, the `camera` flag
//! first and frames only after the host's yes; off, the frames stop on
//! every connection first and the flag goes after.

use std::rc::Rc;

use postrinch_social::SelfChange;
use tokio::sync::oneshot;

use super::camera::{Off, On, Video, room_for};
use super::engine::Engine;
use super::pair::Work;
use super::view::{CameraState, Notice};
use crate::Camera;

impl Engine {
    /// Turn the camera on with `camera` (or switch to it while on), or off
    /// with `None`, in §9.5's order.
    pub(crate) fn set_camera(self: &Rc<Self>, camera: Option<Camera>) {
        if self.ended() {
            return;
        }
        match camera {
            Some(camera) => self.camera_on(camera),
            None => self.camera_off(),
        }
        self.changed();
    }

    fn camera_on(self: &Rc<Self>, camera: Camera) {
        let room = {
            let st = self.st.borrow();
            let max = self.handle.call().limits.max_video_tracks;
            room_for(Video::Camera, &st.people, &st.me, max)
        };
        let mut st = self.st.borrow_mut();
        match st.camera.turn_on(room) {
            On::Ask => {
                st.cam = Some(camera);
                st.camera_asks += 1;
                drop(st);
                self.update(SelfChange {
                    camera: Some(true),
                    ..SelfChange::default()
                });
            }
            On::Switch => {
                st.cam = Some(camera);
                let sending = st.camera.sending();
                drop(st);
                if sending {
                    self.attach_all();
                }
            }
            On::Refused(notice) => st.notices.push(notice),
        }
    }

    /// Off: each pair stops sending the camera as a step of its own work,
    /// after whatever it is doing (an attach waiting on rinch-rtc, say), so
    /// nothing puts the camera back on a connection after it. Once every
    /// pair has, the host is told, and the pairs renegotiate the section's
    /// new direction.
    fn camera_off(self: &Rc<Self>) {
        let off = {
            let mut st = self.st.borrow_mut();
            st.cam = None;
            st.camera.turn_off()
        };
        self.video_off(Video::Camera, off);
    }

    /// Carry out turning `video` off as `off` says.
    pub(crate) fn video_off(self: &Rc<Self>, video: Video, off: Off) {
        match off {
            Off::StopThenTell => {
                let stopped: Vec<oneshot::Receiver<()>> = self
                    .pairs()
                    .iter()
                    .map(|pair| {
                        let (done, stopped) = oneshot::channel();
                        pair.push(Work::Stop(video, done));
                        stopped
                    })
                    .collect();
                let engine = Rc::downgrade(self);
                rinch_core::unowned(|| {
                    rinch_core::spawn_local(async move {
                        // A pair closed meanwhile drops its sender: its
                        // connection, and the video on it, are gone.
                        for stop in stopped {
                            let _ = stop.await;
                        }
                        if let Some(engine) = engine.upgrade() {
                            engine.video_stopped(video);
                        }
                    })
                });
            }
            Off::Tell => self.update(video.change(false)),
            Off::Nothing => {}
        }
    }

    /// Every pair has stopped sending `video`: tell the host, unless it
    /// was asked for again meanwhile (that ask, sent already, stands, and
    /// a `false` now would undo it), another turn off is still stopping
    /// frames (its end tells it), or the call is over. Until then a line
    /// that comes back sends no `false` either (`resend_own`).
    fn video_stopped(&self, video: Video) {
        let tell = {
            let mut st = self.st.borrow_mut();
            match video {
                Video::Camera => st.camera.stopped(),
                Video::Screen => st.screen.stopped(),
            }
        };
        if self.ended() {
            return;
        }
        if tell {
            self.update(video.change(false));
        }
        for pair in self.pairs() {
            pair.push(Work::Offer);
        }
    }

    /// One's camera as the host has admitted it, from a snapshot: on from
    /// the join if the join's `camera` was taken (§9.5 *Video caps*), and
    /// off if the host holds it off (after a resume that kept nothing, or
    /// a move), which the person is told.
    pub(crate) fn own_camera_as_admitted(self: &Rc<Self>) {
        let mut st = self.st.borrow_mut();
        if st.camera.state() == CameraState::Starting {
            return;
        }
        let admitted = st.me.camera;
        if st.camera.sending() && !admitted {
            st.camera.held_off();
            st.cam = None;
            st.notices.push(Notice::CameraStopped);
            drop(st);
            self.attach_all();
            return;
        }
        if st.camera.sending() || st.cam.is_none() {
            return;
        }
        if admitted {
            st.camera.admitted();
        } else {
            st.cam = None;
            st.notices.push(Notice::VideoLimit);
        }
    }
}
