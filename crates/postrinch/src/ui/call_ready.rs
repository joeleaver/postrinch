//! Getting ready for a call, after the calls mockup's "Getting ready",
//! "Getting ready to start" and "No mic, camera refused"
//! (`design/mockups/ofscp-calls.html`): in the call channel, who is in
//! the call (or that a call starts here), the camera's preview with the
//! microphone and camera buttons, the microphone, camera and speaker
//! pickers with the microphone's level, and Cancel and Join (or Start
//! call).
//!
//! It shows a [`Ready`] and changes only its choice; what opens the
//! devices is `call_ready_devices::drive`. Join hands the open devices
//! and the choice to `on_join`.

use std::rc::Rc;

use postrinch_calls::{Device, DeviceProblem, lit};
use rinch::prelude::*;

use crate::call_ready::{Heading, OnJoin, Ready, Status};
use crate::ui::call_ready_preview::call_ready_preview;

/// The meter's segments, as the mockup draws it.
const SEGMENTS: usize = 16;

/// The system default's entry in a picker, first, as the mockup's
/// speaker menu shows it.
const SYSTEM_DEFAULT: &str = "System default";
/// Its value in the picker: no device's id, which the system makes of
/// text without a NUL.
const SYSTEM_DEFAULT_VALUE: &str = "\0system-default";

/// Which picker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Microphone,
    Camera,
    Speaker,
}

/// What a picker offers: the devices, or why there is none to use.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Picker {
    devices: Vec<Device>,
    trouble: Option<&'static str>,
}

impl Picker {
    /// A key that changes whenever the picker must be built again.
    fn key(&self) -> String {
        let ids: Vec<&str> = self.devices.iter().map(|d| d.id.as_str()).collect();
        format!("{}\u{1f}{}", ids.join("\u{1e}"), self.trouble.unwrap_or(""))
    }
}

#[component]
pub fn call_ready(
    ready: Ready,
    heading: Memo<Heading>,
    on_join: OnJoin,
    on_cancel: Rc<dyn Fn()>,
) -> NodeHandle {
    let in_call = Memo::new(move || matches!(heading.get(), Heading::InCall(_)));
    let mic_open = Memo::new(move || ready.microphone.get() == Status::Open);
    // Not while the microphone is still starting (`Ready::may_join`).
    let join = Rc::new(move || {
        if ready.may_join() {
            on_join(ready.joining());
        }
    });
    let meter: Vec<NodeHandle> = (0..SEGMENTS)
        .map(|n| {
            rsx! {
                i { class: {move || if lit(ready.level.get(), SEGMENTS) > n { "on" } else { "" }} }
            }
        })
        .collect();
    rsx! {
        div { class: "cready",
            if in_call.get() {
                span { class: "cready-live",
                    i { class: "cready-dot" }
                    span { {move || heading.get().text()} }
                }
            } else {
                b { class: "cready-start", {move || heading.get().text()} }
            }
            div { class: "cready-grid",
                {call_ready_preview(__scope, ready)}
                div { class: "cready-fields",
                    label { "Microphone" }
                    {picker(__scope, ready, Kind::Microphone)}
                    div {
                        class: "cready-meter",
                        style: {move || if mic_open.get() { "" } else { "display: none" }},
                        {meter}
                    }
                    label { "Camera" }
                    {picker(__scope, ready, Kind::Camera)}
                    label { "Speaker" }
                    {picker(__scope, ready, Kind::Speaker)}
                }
                div { class: "cready-foot",
                    Button { variant: "default", size: "sm", onclick: move || on_cancel(), "Cancel" }
                    Button {
                        variant: "filled",
                        size: "sm",
                        class: "cready-go",
                        disabled: {move || !ready.may_join()},
                        onclick: { let join = join.clone(); move || join() },
                        {move || heading.get().go()}
                    }
                }
            }
        }
    }
}

/// A device picker: the system default, then the devices plugged in, the
/// one in use chosen; or, in the warning's colours, why there is none to
/// use. Picking one with a problem tries it.
fn picker(__scope: &mut RenderScope, ready: Ready, kind: Kind) -> NodeHandle {
    let shown = Memo::new(move || {
        let lists = ready.lists.get();
        let (devices, status) = match kind {
            Kind::Microphone => (lists.microphones, ready.microphone.get()),
            Kind::Camera => (lists.cameras, ready.camera.get()),
            Kind::Speaker => (lists.speakers, ready.speaker.get()),
        };
        let trouble = match status {
            Status::Problem(problem) => Some(trouble(kind, &problem)),
            _ => None,
        };
        Picker { devices, trouble }
    });
    let chosen = move || match kind {
        Kind::Microphone => ready.microphone_id(),
        Kind::Camera => ready.camera_id(),
        Kind::Speaker => ready.speaker_id(),
    };
    let choose = move |value: String| {
        let id = (value != SYSTEM_DEFAULT_VALUE).then_some(value);
        match kind {
            Kind::Microphone => ready.choose_microphone(id),
            Kind::Camera => ready.choose_camera(id),
            Kind::Speaker => ready.choose_speaker(id),
        }
    };
    let options = |devices: &[Device]| {
        let default = SelectOption::new(SYSTEM_DEFAULT_VALUE, SYSTEM_DEFAULT);
        let devices = devices
            .iter()
            .map(|d| SelectOption::new(d.id.clone(), d.name.clone()));
        std::iter::once(default).chain(devices).collect::<Vec<_>>()
    };
    let shown_value = move || {
        if shown.get().trouble.is_some() {
            String::new()
        } else {
            chosen().unwrap_or_else(|| SYSTEM_DEFAULT_VALUE.to_owned())
        }
    };
    rsx! {
        div { class: "cready-pick",
            for p in [shown.get()] {
                div {
                    key: p.key(),
                    class: if p.trouble.is_some() { "cready-sel bad" } else { "cready-sel" },
                    Select {
                        data: options(&p.devices),
                        placeholder: p.trouble.unwrap_or(""),
                        value_fn: shown_value,
                        onchange: move |value: String| choose(value),
                    }
                }
            }
        }
    }
}

/// Why a device can't be used, in its picker.
fn trouble(kind: Kind, problem: &DeviceProblem) -> &'static str {
    match (problem, kind) {
        (DeviceProblem::Missing, Kind::Microphone) => "No microphone found",
        (DeviceProblem::Missing, Kind::Camera) => "No camera found",
        (DeviceProblem::Missing, Kind::Speaker) => "No speaker found",
        (DeviceProblem::Refused, _) => "Not allowed",
        (DeviceProblem::InUse, _) => "In use by another program",
        (DeviceProblem::TimedOut, _) => "Didn't start in time",
        (DeviceProblem::Failed(_), _) => "Didn't start",
    }
}

pub const CSS: &str = r#"
.cready { flex: 1; min-height: 0; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 14px; padding: 24px; color: var(--muted); }
.cready-live { display: flex; align-items: center; gap: 6px; font-size: 12px; font-weight: 600; color: var(--live); text-transform: uppercase; letter-spacing: .04em; }
.cready-dot { flex: none; width: 7px; height: 7px; border-radius: 50%; background: var(--live); }
.cready-start { color: var(--ink); font-size: 15px; font-weight: 700; }
.cready-grid { display: grid; grid-template-columns: 340px 280px; gap: 22px; align-items: start; }
.cready-fields { display: flex; flex-direction: column; gap: 6px; }
.cready-fields > label { font-size: 12.5px; color: var(--muted); margin-top: 6px; }
.cready-sel .rinch-select__input { height: 34px; min-height: 34px; border: 1px solid var(--field); border-radius: 6px; background: var(--surface); color: var(--ink); font-size: 13px; }
.cready-sel.bad .rinch-select__input { color: var(--trouble); border-color: var(--warn-line); background: var(--warn-bg); }
.cready-sel.bad .rinch-select__display { color: var(--trouble); }
.cready-meter { display: flex; gap: 2px; height: 6px; }
.cready-meter i { flex: 1; border-radius: 2px; background: var(--line); }
.cready-meter i.on { background: var(--live); }
.cready-foot { grid-column: 1 / -1; display: flex; justify-content: flex-end; gap: 8px; margin-top: 14px; }
"#;
