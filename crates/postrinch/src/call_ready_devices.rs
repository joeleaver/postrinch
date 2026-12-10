//! The getting-ready screen on the real devices: fills a [`Ready`] from
//! `postrinch_calls` and follows the person's choices. The view
//! (`ui::call_ready`) only reads and changes the `Ready`; this opens and
//! closes what it says.
//!
//! - The lists are read at once and again whenever a device is plugged in
//!   or taken out.
//! - The microphone in use (`Ready::microphone_id`) is opened, with its
//!   level on the meter, and opened again when that changes: another
//!   chosen, or the one chosen taken out. Off keeps it open and silent.
//! - The camera is opened while it is on and closed while it is off, so
//!   its light says what it does.
//! - The speaker is where the call will play.
//! - Each change of choice is handed to `remember`.
//!
//! Everything opened is held in the `Ready`'s signals, so it closes when
//! the screen goes, unless Join handed it on.

use std::cell::Cell;
use std::rc::Rc;

use postrinch_calls::{Camera, DeviceChoice, DeviceProblem, Microphone};
use rinch::prelude::*;
use rinch::{Effect, untracked};

use crate::call_ready::{Ready, Status};

/// The devices chosen for the last call, from the settings file.
pub fn remembered() -> DeviceChoice {
    crate::appearance::Settings::load().call_devices
}

/// Keep `choice` in the settings file for the next call.
pub fn remember(state: crate::state::State, choice: &DeviceChoice) {
    let choice = choice.clone();
    state.save_settings("call devices", move |s| s.call_devices = choice);
}

/// A device that is wanted: not known until the devices are listed, then
/// the one to use, or none plugged in.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Wanted {
    Unlisted,
    None,
    Device(String),
}

/// Run `ready` on the real devices for as long as the component calling
/// this is mounted, handing each change of choice to `remember`.
pub fn drive(ready: Ready, remember: impl Fn(&DeviceChoice) + 'static) {
    let listed = Signal::new(false);
    let relist = move || {
        spawn_local(async move {
            let lists = postrinch_calls::list().await;
            ready.lists.set(lists);
            listed.set(true);
        });
    };
    relist();
    postrinch_calls::on_devices_changed(relist);

    let wanted = |listed: Signal<bool>, id: Option<String>| match (listed.get(), id) {
        (false, _) => Wanted::Unlisted,
        (true, None) => Wanted::None,
        (true, Some(id)) => Wanted::Device(id),
    };
    let microphone = Memo::new(move || wanted(listed, ready.microphone_id()));
    let camera = Memo::new(move || {
        let on = ready.choice.with(|c| c.camera_on);
        (wanted(listed, ready.camera_id()), on)
    });
    let speaker = Memo::new(move || wanted(listed, ready.speaker_id()));
    let microphone_on = Memo::new(move || ready.choice.with(|c| c.microphone_on));

    let opening = Rc::new(Cell::new(0u64));
    Effect::new(move || {
        let wanted = microphone.get();
        untracked(|| open_microphone(ready, wanted, &opening));
    });
    let opening = Rc::new(Cell::new(0u64));
    Effect::new(move || {
        let (wanted, on) = camera.get();
        untracked(|| open_camera(ready, wanted, on, &opening));
    });
    Effect::new(move || {
        let wanted = speaker.get();
        untracked(|| choose_speaker(ready, wanted));
    });
    Effect::new(move || {
        let on = microphone_on.get();
        untracked(|| {
            if let Some(mic) = ready.opened_microphone.get() {
                mic.set_on(on);
            }
        });
    });

    let first = Cell::new(true);
    Effect::new(move || {
        let choice = ready.choice.get();
        if !first.replace(false) {
            remember(&choice);
        }
    });
}

/// The status of a device that is not wanted open: still listing, or none
/// plugged in.
fn not_open(wanted: &Wanted) -> Status {
    match wanted {
        Wanted::Unlisted => Status::Starting,
        _ => Status::Problem(DeviceProblem::Missing),
    }
}

/// Open the microphone `wanted`, closing the one open first. `opening`
/// counts the opens, so one that finishes after a later one began is
/// dropped.
fn open_microphone(ready: Ready, wanted: Wanted, opening: &Rc<Cell<u64>>) {
    ready.opened_microphone.set(None);
    ready.level.set(0.0);
    let Wanted::Device(id) = wanted else {
        ready.microphone.set(not_open(&wanted));
        return;
    };
    ready.microphone.set(Status::Starting);
    let this = opening.get() + 1;
    opening.set(this);
    let opening = opening.clone();
    spawn_local(async move {
        let opened = Microphone::open(Some(&id)).await;
        if opening.get() != this {
            return;
        }
        match opened {
            Ok(mic) => {
                let on = ready.choice.try_with(|c| c.microphone_on).unwrap_or(true);
                mic.set_on(on);
                mic.on_level(move |level| ready.level.set(level));
                // Taken out: the list changes too, and the next one opens.
                mic.on_ended(move || {
                    ready
                        .microphone
                        .set(Status::Problem(DeviceProblem::Missing))
                });
                ready.opened_microphone.set(Some(mic));
                ready.microphone.set(Status::Open);
            }
            Err(problem) => {
                tracing::info!("the microphone did not open: {problem}");
                ready.microphone.set(Status::Problem(problem));
            }
        }
    });
}

/// Open the camera `wanted` while it is `on`, closing the one open first;
/// closed while off.
fn open_camera(ready: Ready, wanted: Wanted, on: bool, opening: &Rc<Cell<u64>>) {
    ready.opened_camera.set(None);
    let this = opening.get() + 1;
    opening.set(this);
    if !on {
        ready.camera.set(Status::Off);
        return;
    }
    let Wanted::Device(id) = wanted else {
        ready.camera.set(not_open(&wanted));
        return;
    };
    ready.camera.set(Status::Starting);
    let opening = opening.clone();
    spawn_local(async move {
        let opened = Camera::open(Some(&id)).await;
        if opening.get() != this {
            return;
        }
        match opened {
            Ok(camera) => {
                camera.on_ended(move || ready.camera.set(Status::Problem(DeviceProblem::Missing)));
                ready.opened_camera.set(Some(camera));
                ready.camera.set(Status::Open);
            }
            Err(problem) => {
                tracing::info!("the camera did not open: {problem}");
                ready.camera.set(Status::Problem(problem));
            }
        }
    });
}

/// Play the call on the speaker `wanted`.
fn choose_speaker(ready: Ready, wanted: Wanted) {
    let Wanted::Device(id) = wanted else {
        ready.speaker.set(not_open(&wanted));
        return;
    };
    spawn_local(async move {
        let status = match postrinch_calls::set_speaker(Some(&id)).await {
            Ok(()) => Status::Open,
            Err(problem) => {
                tracing::info!("the speaker was not chosen: {problem}");
                Status::Problem(problem)
            }
        };
        ready.speaker.set(status);
    });
}
