//! The window in Social over the demo store, on its call channel standup
//! (`social_visual_window.rs`), for the call screen's visual tests: the
//! devices and the call are not reached (`call_ui::Reach`), and what the
//! screen does, and the desktop notices shown, are kept to look at. A
//! call is put on the screen by hand, as the media would tell it
//! (`call_test_views.rs`).

use std::cell::RefCell;

use postrinch_commands::{CallPowers, SocialPlaceInfo};
use postrinch_store::PlaceRef;

use crate::call_act::Act;
use crate::call_stage::Seen;
use crate::call_started::Notice;
use crate::call_test_views::{Person, call};
use crate::call_ui::{Live, Origin, Reach};
use crate::social_ui::place_ref;
use crate::state::State;
use crate::ui::social_visual_window::Window;

thread_local! {
    /// What the screen handed on, in order.
    static ACTS: RefCell<Vec<Act>> = const { RefCell::new(Vec::new()) };
    /// The desktop notices shown, title and body, with what a click on
    /// each does.
    static NOTICES: RefCell<Vec<Notice>> = const { RefCell::new(Vec::new()) };
}

/// Nothing reached; what the screen does kept in [`ACTS`].
const KEPT: Reach = Reach {
    devices: |_, _| {},
    acting: |_| std::rc::Rc::new(|act| ACTS.with(|a| a.borrow_mut().push(act))),
    join: |_, _, _| false,
    rejoin: |_, _, _, _| false,
    camera: |_| Box::pin(async { Err(postrinch_calls::DeviceProblem::Missing) }),
    screen: || Box::pin(async { Err(postrinch_calls::DeviceProblem::Refused) }),
    notice: |notice| {
        NOTICES.with(|n| n.borrow_mut().push(notice));
        None
    },
};

/// The window on standup.
pub struct OnStandup {
    pub w: Window,
    pub standup: PlaceRef,
}

impl OnStandup {
    /// The demo window with Rust Audio open on standup, which takes calls,
    /// where the person may do `powers`.
    pub fn open(powers: CallPowers) -> Self {
        let mut w = Window::demo();
        w.state.social.call.reach.set(KEPT);
        ACTS.with(|a| a.borrow_mut().clear());
        NOTICES.with(|n| n.borrow_mut().clear());
        w.open("Rust Audio", ".sstream-scroll .smsg");
        let info = standup(w.state);
        let standup = place_ref(&info);
        w.state.social.places.update(|(_, places)| {
            for p in places.iter_mut().filter(|p| place_ref(p) == standup) {
                p.call_powers = powers;
            }
        });
        w.state.social.call.takes.update(|t| {
            t.insert(standup.clone(), true);
        });
        w.state.choose_social_tab(Some(standup.clone()));
        let mut on = Self { w, standup };
        on.w.until("standup", |w| w.app.query(".scall").is_some());
        on
    }

    /// In standup's call, joined `since` seconds ago, with `people`.
    pub fn in_call(&mut self, people: &[Person], since: i64) {
        let ui = self.w.state.social.call;
        let now = crate::dates::now();
        ui.live.set(Some(Live {
            place: self.standup.clone(),
            direct: false,
            since: Some(now.timestamp() - jiff::SignedDuration::from_secs(since)),
            join: 1,
            from: Origin {
                view: self.w.state.social.open.get(),
                name: "standup".into(),
                group: Some("Rust Audio".into()),
            },
            lost: None,
        }));
        self.show(people);
    }

    /// The call as the media now tells it.
    pub fn show(&mut self, people: &[Person]) {
        let (seen, _tracks) = Seen::of(&call(people));
        self.w.state.social.call.view.set(Some(seen));
        self.w.app.settle();
    }

    /// The desktop notices shown since the last look.
    pub fn notices(&self) -> Vec<Notice> {
        NOTICES.with(|n| std::mem::take(&mut *n.borrow_mut()))
    }

    /// What the screen handed on since the last look.
    pub fn acts(&self) -> Vec<Act> {
        ACTS.with(|a| std::mem::take(&mut *a.borrow_mut()))
    }
}

/// standup, as the window lists it.
fn standup(state: State) -> SocialPlaceInfo {
    let places = state.social.places.get().1;
    places
        .into_iter()
        .find(|p| p.name.ends_with("standup") || p.place.id.ends_with("/standup"))
        .expect("Rust Audio lists standup")
}
