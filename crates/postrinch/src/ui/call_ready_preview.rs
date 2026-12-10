//! The getting-ready screen's preview: the camera as a mirror, with the
//! buttons that say whether the call is joined with the microphone and
//! the camera on; or, where the camera can't be shown, why.

use postrinch_calls::{DeviceProblem, MediaView};
use rinch::prelude::*;

use crate::call_ready::{Ready, Status};
use crate::ui::icons::{Icon, icon};

#[component]
pub fn call_ready_preview(ready: Ready) -> NodeHandle {
    let camera = Memo::new(move || ready.camera.get());
    let mic_usable = Memo::new(move || ready.microphone.get() == Status::Open);
    rsx! {
        div { class: "cready-preview",
            match camera.get() {
                Status::Open => div { class: "cready-cam",
                    for cam in ready.opened_camera.get() {
                        div { key: cam.id(), class: "cready-cam",
                            MediaView { track: cam.view(), mirrored: true, style: "width: 100%; height: 100%;" }
                        }
                    }
                },
                Status::Starting => div { class: "cready-cam" },
                Status::Off => div { class: "cready-said",
                    {icon(__scope, Icon::CameraOff)}
                    span { "Your camera is off." }
                },
                Status::Problem(problem) => div { class: "cready-said",
                    {icon(__scope, Icon::CameraOff)}
                    span { {camera_trouble(&problem)} }
                    {settings_button(__scope, &problem)}
                },
            }
            div { class: "cready-over",
                if mic_usable.get() {
                    button {
                        class: {move || toggle_class(ready.choice.get().microphone_on)},
                        title: {move || mic_title(ready.choice.get().microphone_on)},
                        onclick: move || ready.toggle_microphone(),
                        if ready.choice.get().microphone_on {
                            {icon(__scope, Icon::Mic)}
                        } else {
                            {icon(__scope, Icon::MicOff)}
                        }
                    }
                }
                if !matches!(camera.get(), Status::Problem(_)) {
                    button {
                        class: {move || toggle_class(ready.choice.get().camera_on)},
                        title: {move || camera_title(ready.choice.get().camera_on)},
                        onclick: move || ready.toggle_camera(),
                        if ready.choice.get().camera_on {
                            {icon(__scope, Icon::Camera)}
                        } else {
                            {icon(__scope, Icon::CameraOff)}
                        }
                    }
                }
            }
        }
    }
}

/// A toggle on the preview: dark while on, light while off, as the call's
/// own controls are.
fn toggle_class(on: bool) -> &'static str {
    if on { "cready-ctl" } else { "cready-ctl off" }
}

fn mic_title(on: bool) -> &'static str {
    if on {
        "Join with the microphone off"
    } else {
        "Join with the microphone on"
    }
}

fn camera_title(on: bool) -> &'static str {
    if on {
        "Join with the camera off"
    } else {
        "Join with the camera on"
    }
}

/// Why the camera can't be shown, in the preview.
pub fn camera_trouble(problem: &DeviceProblem) -> &'static str {
    match problem {
        DeviceProblem::Refused => "Postrinch isn't allowed to use the camera.",
        DeviceProblem::Missing => "No camera found.",
        DeviceProblem::InUse => "Another program is using the camera.",
        DeviceProblem::TimedOut => "The camera didn't start in time.",
        DeviceProblem::Failed(_) => "The camera didn't start.",
    }
}

/// The system's page for which programs may use the camera, where it has
/// one to open (macOS, Windows). Linux has none.
fn camera_settings() -> Option<&'static str> {
    if cfg!(target_os = "macos") {
        Some("x-apple.systempreferences:com.apple.preference.security?Privacy_Camera")
    } else if cfg!(target_os = "windows") {
        Some("ms-settings:privacy-webcam")
    } else {
        None
    }
}

/// "Open camera settings", for a camera refused where the system has a
/// page to allow it on.
fn settings_button(__scope: &mut RenderScope, problem: &DeviceProblem) -> Option<NodeHandle> {
    let page = camera_settings().filter(|_| *problem == DeviceProblem::Refused)?;
    Some(rsx! {
        button {
            class: "cready-settings",
            onclick: move || {
                if let Err(e) = open::that_detached(page) {
                    tracing::warn!("the camera settings did not open: {e}");
                }
            },
            "Open camera settings"
        }
    })
}

pub const CSS: &str = r#"
.cready-preview { height: 192px; border-radius: 10px; background: var(--stage); position: relative; overflow: hidden; display: flex; align-items: center; justify-content: center; }
.cready-cam { position: absolute; left: 0; top: 0; right: 0; bottom: 0; }
.cready-said { display: flex; flex-direction: column; align-items: center; gap: 8px; color: var(--on-stage); font-size: 13px; padding: 0 16px; text-align: center; }
.cready-said svg { width: 28px; height: 28px; }
.cready-settings { height: 28px; padding: 0 14px; border-radius: 6px; border: 1px solid var(--field); background: var(--surface); color: var(--ink-2); font-size: 13px; cursor: pointer; }
.cready-over { position: absolute; left: 10px; bottom: 10px; display: flex; gap: 6px; }
.cready-ctl { height: 32px; min-width: 44px; border-radius: 16px; border: 0; background: var(--stage-control); color: var(--on-stage-control); display: flex; align-items: center; justify-content: center; padding: 0 12px; cursor: pointer; }
.cready-ctl.off { background: var(--on-stage-control); color: var(--stage-control); }
.cready-ctl svg { width: 15px; height: 15px; }
"#;
