//! Getting ready for a call (ui/call_ready.rs), in its three states from
//! the calls mockup: a call on (ready), a call to start (readyStart), and
//! no microphone with the camera refused (readyBad). The view is laid out
//! in the window's fonts, theme and style sheets where a call channel
//! shows, beside the rail and sidebar's width, and looked at as a person
//! sees it (social_visual_checks.rs). Its `Ready` is filled by hand:
//! there are no devices in a test.

use std::cell::RefCell;
use std::rc::Rc;

use postrinch_calls::{Device, DeviceChoice, DeviceLists, DeviceProblem};
use rinch::prelude::*;
use rinch::testing::TestApp;

use super::call_ready::call_ready;
use super::social_visual_checks::*;
use super::social_visual_window::{HEIGHT, WIDTH};
use crate::call_ready::{Heading, Joining, Ready, Status};

/// The rail and the sidebar's width: the view sits where a channel does.
const BESIDE: u32 = 300;

/// The view, mounted, with what its buttons handed on.
struct View {
    app: TestApp,
    ready: Ready,
    joined: Rc<RefCell<Vec<Joining>>>,
    cancelled: Rc<RefCell<u32>>,
}

fn device(id: &str, name: &str) -> Device {
    Device {
        id: id.into(),
        name: name.into(),
    }
}

/// Two microphones, a camera and a speaker plugged in.
fn plugged_in() -> DeviceLists {
    DeviceLists {
        microphones: vec![
            device("mic-1", "Desk microphone"),
            device("mic-2", "USB headset"),
        ],
        cameras: vec![device("cam-1", "Front camera")],
        speakers: vec![device("out-1", "Speakers")],
    }
}

impl View {
    /// The view under `heading`, its `Ready` set by `fill`.
    fn open(heading: Heading, fill: impl Fn(Ready) + 'static) -> Self {
        let joined: Rc<RefCell<Vec<Joining>>> = Rc::default();
        let cancelled: Rc<RefCell<u32>> = Rc::default();
        let made: Rc<RefCell<Option<Ready>>> = Rc::default();
        let (j, c, m) = (joined.clone(), cancelled.clone(), made.clone());
        let app = TestApp::builder(move |__scope| {
            let ready = Ready::new(DeviceChoice::default());
            fill(ready);
            *m.borrow_mut() = Some(ready);
            let heading = Memo::new({
                let heading = heading.clone();
                move || heading.clone()
            });
            let j = j.clone();
            let c = c.clone();
            let view = call_ready(
                __scope,
                ready,
                heading,
                Rc::new(move |joining| j.borrow_mut().push(joining)),
                Rc::new(move || *c.borrow_mut() += 1),
            );
            rsx! {
                div { class: "app", style: "height: 100%;",
                    style { {crate::ui::palette::LIGHT} }
                    style { {crate::ui::sheets::window_css()} }
                    div { style: "display: flex; height: 100%;",
                        div { style: {format!("width: {BESIDE}px; flex: none;")} }
                        div { style: "flex: 1; display: flex; min-width: 0; background: var(--surface);",
                            {view}
                        }
                    }
                }
            }
        })
        .size(WIDTH, HEIGHT)
        .fonts(crate::fonts::FONTS)
        .theme(crate::fonts::theme())
        .mount();
        let ready = made.borrow().expect("the view was built");
        let mut view = Self {
            app,
            ready,
            joined,
            cancelled,
        };
        view.app.settle();
        view
    }

    /// A call on, everything open, and the microphone heard at `level`:
    /// the microphone and camera chosen, the speaker the system default,
    /// as the mockup shows them.
    fn ready(heading: Heading, level: f32) -> Self {
        Self::open(heading, move |ready| {
            ready.choose_microphone(Some("mic-1".into()));
            ready.choose_camera(Some("cam-1".into()));
            ready.set_lists(plugged_in());
            ready.microphone.set(Status::Open);
            ready.camera.set(Status::Open);
            ready.speaker.set(Status::Open);
            ready.level.set(level);
        })
    }
}

fn in_the_call() -> Heading {
    Heading::InCall(vec!["Mira".into(), "Tomás".into(), "Ada".into()])
}

/// A call on: who is in it over the preview and the pickers, the preview
/// on the left with the microphone and camera buttons on it, each picker
/// named and showing its device, the meter lit to the level, and Cancel
/// then Join at the foot on the right.
#[test]
fn getting_ready_shows_the_call_the_preview_and_the_devices() {
    let v = View::ready(in_the_call(), 0.56);
    let app = &v.app;
    let heading = reads_at(app, ".cready-live", "Mira, Tomás and Ada are in the call");
    assert!(app.query(".cready-start").is_none(), "no start line");
    let preview = seen_at(app, ".cready-preview");
    let fields = seen_at(app, ".cready-fields");
    apart(
        &[heading, preview, fields],
        "the heading, preview and pickers",
    );
    assert!(
        heading.y + heading.height <= preview.y,
        "the heading on top"
    );
    assert!(
        fields.x > preview.x + preview.width,
        "the pickers beside it"
    );
    assert!(
        (preview.width - 340.0).abs() < 1.0 && (preview.height - 192.0).abs() < 1.0,
        "the mockup's size: {preview:?}"
    );

    let toggles = app.query_all(".cready-ctl");
    assert_eq!(toggles.len(), 2, "the microphone and camera buttons");
    let boxes: Vec<_> = toggles
        .iter()
        .map(|t| within_seen(app, t, preview))
        .collect();
    apart(&boxes, "the buttons");
    assert!(toggles.iter().all(|t| t.query_selector("svg").is_some()));
    assert!(
        toggles.iter().all(|t| !app
            .attribute(t, "class")
            .unwrap_or_default()
            .contains("off")),
        "both on"
    );

    let mut labels = Vec::new();
    for name in ["Microphone", "Camera", "Speaker"] {
        let b = reads_at(app, ".cready-fields > label", name);
        within(b, fields, name);
        labels.push(b);
    }
    let mut shown = Vec::new();
    for name in ["Desk microphone", "Front camera", "System default"] {
        let b = reads_at(app, ".cready-sel .rinch-select__display", name);
        within(b, fields, name);
        shown.push(b);
    }
    apart(&[labels.clone(), shown.clone()].concat(), "the pickers");
    for (label, picked) in labels.iter().zip(&shown) {
        assert!(picked.y > label.y, "each device under its name");
    }
    assert!(
        app.query_all(".cready-sel.bad").is_empty(),
        "no trouble shown"
    );

    let meter = seen_at(app, ".cready-meter");
    assert!(
        meter.y > shown[0].y && meter.y < labels[1].y,
        "under the microphone"
    );
    let segments = app.query_all(".cready-meter i");
    assert_eq!(segments.len(), 16);
    let lit = app.query_all(".cready-meter i.on");
    assert_eq!(lit.len(), 9, "0.56 of 16");
    for segment in &segments {
        within_seen(app, segment, meter);
    }

    let cancel = reads_at(app, ".cready-foot button", "Cancel");
    let join = reads_at(app, ".cready-foot button", "Join");
    assert!(join.x > cancel.x + cancel.width, "Join is rightmost");
    assert!(cancel.y > preview.y + preview.height, "at the foot");
    let grid = seen_at(app, ".cready-grid");
    within(join, grid, "Join");
    assert!(
        (join.x + join.width - (grid.x + grid.width)).abs() < 1.0,
        "Join on the right edge"
    );
}

/// The meter follows the level as it changes.
#[test]
fn the_meter_follows_the_level() {
    let mut v = View::ready(in_the_call(), 0.0);
    assert!(v.app.query_all(".cready-meter i.on").is_empty(), "quiet");
    v.ready.level.set(1.0);
    v.app.settle();
    assert_eq!(v.app.query_all(".cready-meter i.on").len(), 16, "loud");
    v.ready.level.set(0.25);
    v.app.settle();
    assert_eq!(v.app.query_all(".cready-meter i.on").len(), 4);
}

/// In a quiet channel the same screen starts a call: its line says so,
/// and the button is Start call.
#[test]
fn getting_ready_to_start_says_start_call() {
    let v = View::ready(Heading::Start("standup".into()), 0.56);
    let app = &v.app;
    reads_at(app, ".cready-start", "Start a call in standup");
    assert!(app.query(".cready-live").is_none(), "nobody is in a call");
    let cancel = reads_at(app, ".cready-foot button", "Cancel");
    let start = reads_at(app, ".cready-foot button", "Start call");
    assert!(start.x > cancel.x + cancel.width, "Start call is rightmost");
}

/// No microphone and the camera refused: each picker says so in the
/// warning's colours, the preview says why it is dark, no meter and no
/// buttons on it, and Join is still there (the call is joined listening
/// only).
#[test]
fn missing_and_refused_devices_say_so_where_they_are_chosen() {
    let v = View::open(in_the_call(), |ready| {
        ready.set_lists(DeviceLists {
            microphones: Vec::new(),
            ..plugged_in()
        });
        ready
            .microphone
            .set(Status::Problem(DeviceProblem::Missing));
        ready.camera.set(Status::Problem(DeviceProblem::Refused));
        ready.speaker.set(Status::Open);
    });
    let app = &v.app;
    let bad = app.query_all(".cready-sel.bad");
    assert_eq!(bad.len(), 2, "the microphone and the camera");
    reads_at(
        app,
        ".cready-sel.bad .rinch-select__display",
        "No microphone found",
    );
    reads_at(app, ".cready-sel.bad .rinch-select__display", "Not allowed");
    for sel in &bad {
        let field = sel.query_selector(".rinch-select__input").unwrap();
        let background = app.computed_style(&field, "background").unwrap_or_default();
        assert!(
            background.contains("#fdf4e3"),
            "the warning's colour: {background}"
        );
    }
    reads_at(app, ".cready-sel .rinch-select__display", "System default");
    let preview = seen_at(app, ".cready-preview");
    let said = reads_at(
        app,
        ".cready-said span",
        "Postrinch isn't allowed to use the camera.",
    );
    within(said, preview, "why");
    assert!(app.query_all(".cready-ctl").is_empty(), "no buttons on it");
    let meter = one(app, ".cready-meter");
    assert_eq!(
        app.computed_style(&meter, "display").as_deref(),
        Some("None"),
        "no meter without a microphone"
    );
    // Open camera settings is where the system has a page for it.
    assert_eq!(
        app.query(".cready-settings").is_some(),
        cfg!(any(target_os = "macos", target_os = "windows"))
    );
    reads_at(app, ".cready-foot button", "Join");
}

/// The camera turned off says so in the preview, and its button stays to
/// turn it on.
#[test]
fn a_camera_turned_off_says_so() {
    let mut v = View::ready(in_the_call(), 0.3);
    let camera = v.app.query_all(".cready-ctl").remove(1);
    v.app.click_on(&camera);
    v.app.settle();
    assert!(!v.ready.choice.get().camera_on);
    // What the driver does when the camera is turned off.
    v.ready.camera.set(Status::Off);
    v.app.settle();
    let app = &v.app;
    reads_at(app, ".cready-said span", "Your camera is off.");
    let toggles = app.query_all(".cready-ctl");
    assert_eq!(toggles.len(), 2);
    assert!(
        app.attribute(&toggles[1], "class")
            .unwrap_or_default()
            .contains("off")
    );
}

/// The microphone and camera buttons say how the call is joined; Join
/// hands that on, and Cancel cancels.
#[test]
fn join_hands_on_the_choice_and_cancel_cancels() {
    let mut v = View::ready(in_the_call(), 0.3);
    let mic = v.app.query_all(".cready-ctl").remove(0);
    v.app.click_on(&mic);
    v.app.settle();
    let mic = v.app.query_all(".cready-ctl").remove(0);
    assert!(
        v.app
            .attribute(&mic, "class")
            .unwrap_or_default()
            .contains("off"),
        "the microphone button shows it off"
    );
    let join = v
        .app
        .query_all(".cready-foot button")
        .into_iter()
        .find(|b| v.app.text(b).contains("Join"))
        .unwrap();
    v.app.click_on(&join);
    v.app.settle();
    {
        let joined = v.joined.borrow();
        assert_eq!(joined.len(), 1);
        assert!(!joined[0].choice.microphone_on && joined[0].choice.camera_on);
    }
    let cancel = v
        .app
        .query_all(".cready-foot button")
        .into_iter()
        .find(|b| v.app.text(b).contains("Cancel"))
        .unwrap();
    v.app.click_on(&cancel);
    v.app.settle();
    assert_eq!(*v.cancelled.borrow(), 1);
}

/// Join waits for the microphone: pressed while it is still starting,
/// the call would be joined with none to be heard through.
#[test]
fn join_waits_while_the_microphone_starts() {
    let mut v = View::open(in_the_call(), |ready| {
        ready.set_lists(plugged_in());
        ready.camera.set(Status::Open);
        ready.speaker.set(Status::Open);
    });
    let join = |v: &View| {
        (v.app.query_all(".cready-foot button").into_iter())
            .find(|b| v.app.text(b).contains("Join"))
            .expect("Join, as the mockup words it")
    };
    let button = join(&v);
    v.app.click_on(&button);
    v.app.settle();
    assert!(v.joined.borrow().is_empty(), "not while it starts");
    v.ready.microphone.set(Status::Open);
    v.app.settle();
    let button = join(&v);
    v.app.click_on(&button);
    v.app.settle();
    assert_eq!(v.joined.borrow().len(), 1, "once it is open");
}

/// Picking another microphone chooses it.
#[test]
fn picking_a_microphone_chooses_it() {
    let mut v = View::ready(in_the_call(), 0.3);
    let trigger = v
        .app
        .query_all(".cready-sel .rinch-select__input")
        .remove(0);
    v.app.click_on(&trigger);
    v.app.settle();
    let option = v
        .app
        .query_all(".rinch-select__option")
        .into_iter()
        .find(|o| v.app.text(o) == "USB headset")
        .expect("the headset offered");
    v.app.click_on(&option);
    v.app.settle();
    assert_eq!(v.ready.choice.get().microphone.as_deref(), Some("mic-2"));
    reads_at(&v.app, ".cready-sel .rinch-select__display", "USB headset");
}

/// Open picker `n` and give its options, in order.
fn open_picker(v: &mut View, n: usize) -> Vec<NodeHandle> {
    let picker = v.app.query_all(".cready-sel").remove(n);
    let trigger = picker.query_selector(".rinch-select__input").unwrap();
    v.app.click_on(&trigger);
    v.app.settle();
    picker.query_selector_all(".rinch-select__option")
}

/// Open picker `n` and pick its option reading `name`.
fn pick_in(v: &mut View, n: usize, name: &str) {
    let option = open_picker(v, n)
        .into_iter()
        .find(|o| v.app.text(o) == name)
        .unwrap_or_else(|| panic!("{name} offered"));
    v.app.click_on(&option);
    v.app.settle();
}

/// Nothing chosen: each picker shows the system default, offered first
/// and once, and picking it after a device goes back to it.
#[test]
fn nothing_chosen_is_the_system_default_offered_first() {
    let mut v = View::open(in_the_call(), |ready| {
        ready.set_lists(plugged_in());
        ready.microphone.set(Status::Open);
        ready.camera.set(Status::Open);
        ready.speaker.set(Status::Open);
    });
    let shown = v.app.query_all(".cready-sel .rinch-select__display");
    assert_eq!(shown.len(), 3);
    for display in &shown {
        assert_eq!(v.app.text(display), "System default");
    }
    let options = open_picker(&mut v, 0);
    let offered: Vec<String> = options.iter().map(|o| v.app.text(o)).collect();
    assert_eq!(
        offered,
        ["System default", "Desk microphone", "USB headset"]
    );
    v.app.click_on(&options[2]);
    v.app.settle();
    assert_eq!(v.ready.choice.get().microphone.as_deref(), Some("mic-2"));
    pick_in(&mut v, 0, "System default");
    assert_eq!(v.ready.choice.get().microphone, None);
    let mic = v
        .app
        .query_all(".cready-sel .rinch-select__display")
        .remove(0);
    assert_eq!(v.app.text(&mic), "System default");
}

/// The speaker chosen goes away: its picker shows the system default the
/// call now plays on.
#[test]
fn a_lost_speaker_shows_the_system_default() {
    let mut v = View::ready(in_the_call(), 0.3);
    v.ready.choose_speaker(Some("out-1".into()));
    v.app.settle();
    reads_at(&v.app, ".cready-sel .rinch-select__display", "Speakers");
    v.ready.speaker_lost("out-1".into());
    v.app.settle();
    let speaker = v
        .app
        .query_all(".cready-sel .rinch-select__display")
        .remove(2);
    assert_eq!(v.app.text(&speaker), "System default");
}
