//! One's own screen share in the call, in the camera's order (§9.5): on,
//! the `screen` flag first and frames only after the host's yes; off, the
//! frames stop on every connection first, each connection's section is
//! stopped for good and renegotiated (so the far side's track ends), and
//! the flag goes after. A share ended from the system's own controls
//! (its "Stop sharing") is turned off the same way.

use std::rc::Rc;

use super::camera::{CameraFlow, On, Video, room_for};
use super::engine::{Engine, State};
use super::view::{CameraState, Notice};
use crate::Screen;

impl State {
    /// `video`'s flow, and its asks sent and not yet answered.
    pub(crate) fn flow(&mut self, video: Video) -> (&mut CameraFlow, &mut u32) {
        match video {
            Video::Camera => (&mut self.camera, &mut self.camera_asks),
            Video::Screen => (&mut self.screen, &mut self.screen_asks),
        }
    }

    /// Let `video`'s device (or share) go: it is not sent.
    pub(crate) fn let_go(&mut self, video: Video) {
        match video {
            Video::Camera => self.cam = None,
            Video::Screen => self.scr = None,
        }
    }
}

impl Engine {
    /// Share `screen` (or switch to it while sharing), or stop sharing
    /// with `None`, in §9.5's order. A share that has ended already (the
    /// person stopped it while it was on its way here) is not turned on.
    pub(crate) fn set_screen(self: &Rc<Self>, screen: Option<Screen>) {
        if self.ended() {
            return;
        }
        match screen {
            Some(screen) if !screen.ended() => self.screen_on(screen),
            Some(_) | None => self.screen_off(),
        }
        self.changed();
    }

    fn screen_on(self: &Rc<Self>, screen: Screen) {
        let room = {
            let st = self.st.borrow();
            let max = self.handle.call().limits.max_video_tracks;
            room_for(Video::Screen, &st.people, &st.me, max)
        };
        let mut st = self.st.borrow_mut();
        match st.screen.turn_on(room) {
            On::Ask => {
                st.scr = Some(screen.clone());
                st.screen_asks += 1;
                drop(st);
                self.watch_screen(&screen);
                self.update(Video::Screen.change(true));
            }
            On::Switch => {
                st.scr = Some(screen.clone());
                let sending = st.screen.sending();
                drop(st);
                self.watch_screen(&screen);
                if sending {
                    self.attach_all();
                }
            }
            On::Refused(notice) => st.notices.push(notice),
        }
    }

    /// Off: as the camera's (`video_off`), but each pair's section for the
    /// share is stopped for good rather than left receiving.
    fn screen_off(self: &Rc<Self>) {
        let off = {
            let mut st = self.st.borrow_mut();
            st.scr = None;
            st.screen.turn_off()
        };
        self.video_off(Video::Screen, off);
    }

    /// Hear the share end from outside Postrinch: the system's own "Stop
    /// sharing", or the window shared closing. Then it is turned off as
    /// if the person had pressed Stop sharing here, if it is still the
    /// share in use.
    fn watch_screen(self: &Rc<Self>, screen: &Screen) {
        let engine = Rc::downgrade(self);
        let id = screen.id();
        rinch_core::unowned(|| {
            screen.on_ended(move || {
                if let Some(engine) = engine.upgrade() {
                    let ours = engine
                        .st
                        .borrow()
                        .scr
                        .as_ref()
                        .is_some_and(|s| s.id() == id);
                    if ours {
                        engine.set_screen(None);
                    }
                }
            });
        });
    }

    /// One's share as the host holds it, from a snapshot: a share the
    /// host holds off (after a resume that kept nothing, or a move) is
    /// stopped here too, and the person told. A join never shares.
    pub(crate) fn own_screen_as_admitted(self: &Rc<Self>) {
        let mut st = self.st.borrow_mut();
        if st.screen.state() == CameraState::Starting {
            return;
        }
        if st.screen.sending() && !st.me.screen {
            st.screen.held_off();
            st.scr = None;
            st.notices.push(Notice::ScreenStopped);
            drop(st);
            self.attach_all();
        }
    }
}
