//! The profile dialog (design/mockups/ofscp-authoring.html, "Profile and
//! avatar"): name, about line, and a picture chosen, dropped or pasted,
//! zoomed with the slider and dragged to place in the square frame, the
//! ring showing where it is cut round. The state is `social_profile`.

use rinch::clipboard::{ClipboardError, ClipboardResult, ImageData};
use rinch::prelude::*;

use crate::social_add_flow::shown_actor;
use crate::social_crop;
use crate::social_profile::ProfileUi;
use crate::state::State;

#[component]
pub fn social_profile_dialog(state: State) -> NodeHandle {
    let ui = state.social.accounts.profile;
    let avatars = state.social.accounts.avatars;
    // A picture pasted while the dialog is open is taken as the new one.
    on_app_key(move |key: &KeyEventData| {
        if ui.actor.get().is_some()
            && key.is_down()
            && key.ctrl
            && key.key.eq_ignore_ascii_case("v")
        {
            paste(ui);
        }
        // The key goes on to the field: it pastes text.
        false
    });
    let current = move || {
        let actor = ui.actor.get()?.to_ascii_lowercase();
        avatars.with(|a| a.get(&actor).cloned())
    };
    rsx! {
        Modal {
            opened_fn: move || ui.actor.get().is_some(),
            onclose: move || ui.close(),
            title: "",
            size: "md",
            // The mockup's profile dialog is wider than the others: see
            // `.profile-modal` below (the class is on the modal's root).
            class: "profile-modal",
            div { class: "dialog social-profile",
                onfiledragenter: move || ui.over.set(true),
                onfiledragleave: move || ui.over.set(false),
                ondropfiles: move |dropped: Vec<rinch::file::LocalFile>| {
                    ui.over.set(false);
                    if let Some(file) = dropped.into_iter().next() {
                        read_file(ui, file);
                    }
                },
                h2 { class: "dialog-title", "Your profile" }
                p { class: "dialog-hint",
                    {|| format!(
                        "{} · seen by everyone your privacy settings allow",
                        shown_actor(&ui.actor.get().unwrap_or_default())
                    )}
                }
                div { class: "profile-top",
                    div {
                        class: {|| if ui.over.get() { "profile-crop profile-over" } else { "profile-crop" }},
                        onmousedown: move || start_drag(ui),
                        // Keyed `for`s, not `if let`, so a new picture
                        // replaces the one shown (rinch#2105).
                        for picture in ui.picture.get() {
                            img {
                                key: picture.id,
                                class: "profile-pic",
                                src: {picture.shown.clone()},
                                style: {|| ui.crop.get().map(|c| c.style()).unwrap_or_default()},
                            }
                        }
                        for url in ui.picture.get().is_none().then(current).flatten() {
                            img { key: url.clone(), class: "profile-pic profile-whole", src: {url.clone()} }
                        }
                        if ui.picture.get().is_none() && current().is_none() {
                            div { class: "profile-empty",
                                {|| if ui.reading.get() { "Reading…" } else { "No picture" }}
                            }
                        }
                        div { class: "profile-ring" }
                    }
                    div { class: "profile-fields",
                        div { class: "add-field",
                            span { class: "add-label", "Name" }
                            TextInput {
                                size: "sm",
                                disabled: {|| ui.saving.get()},
                                value_fn: move || ui.name.get(),
                                oninput: move |v: String| ui.name.set(v),
                            }
                        }
                        div { class: "add-field",
                            span { class: "add-label", "About" }
                            TextInput {
                                size: "sm",
                                disabled: {|| ui.saving.get()},
                                value_fn: move || ui.about.get(),
                                oninput: move |v: String| ui.about.set(v),
                            }
                        }
                    }
                }
                div { class: "profile-zoom",
                    div { class: "profile-slider",
                        Slider {
                            min: 0.0,
                            max: 100.0,
                            step: 1.0,
                            size: "sm",
                            disabled: {|| ui.picture.get().is_none() || ui.saving.get()},
                            value_signal: ui.zoom,
                            onchange: move |v: f64| ui.zoom_to(v),
                        }
                    }
                    span { class: "settings-hint profile-zoom-hint", "Zoom · drag to place" }
                    span { class: "add-spacer" }
                    Button {
                        variant: "default",
                        size: "sm",
                        disabled: {|| ui.saving.get()},
                        onclick: move || choose(ui),
                        "Choose picture…"
                    }
                }
                p { class: "settings-hint", "Drop a picture here or paste one. It is cropped to a square and uploaded." }
                for error in ui.error.get() {
                    p { key: error.clone(), class: "add-error", {error.clone()} }
                }
                div { class: "dialog-actions",
                    Button { variant: "default", size: "sm", onclick: move || ui.close(), "Cancel" }
                    Button {
                        variant: "filled",
                        size: "sm",
                        disabled: {|| ui.busy()},
                        onclick: move || ui.save(state),
                        "Save"
                    }
                }
            }
        }
    }
}

/// Drag the new picture in the frame from where the mouse went down.
fn start_drag(ui: ProfileUi) {
    let Some(crop) = ui.crop.get() else {
        return;
    };
    // `Drag::start_context` is empty until the drag starts.
    let start = get_click_context();
    let from = (crop.x, crop.y);
    let (sx, sy) = (start.mouse_x, start.mouse_y);
    Drag::absolute()
        .on_move(move |x, y| ui.drag(from, (x - sx, y - sy)))
        .start();
}

/// "Choose picture…": a file from this computer.
fn choose(ui: ProfileUi) {
    let picked = rinch::dialogs::open_file()
        .add_filter("Pictures", &["png", "jpg", "jpeg", "gif", "webp"])
        .pick_file();
    let Some(path) = picked else {
        return;
    };
    match rinch::file::LocalFile::from_path(&path) {
        Ok(file) => read_file(ui, file),
        Err(e) => ui.error.set(Some(format!(
            "{} could not be read: {}.",
            path.file_name()
                .unwrap_or(path.as_os_str())
                .to_string_lossy(),
            crate::social_said::said_of_io(&e)
        ))),
    }
}

/// Read a file chosen or dropped as the new picture.
fn read_file(ui: ProfileUi, file: rinch::file::LocalFile) {
    let name = file.name().to_owned();
    let Some(generation) = ui.giving() else {
        return;
    };
    file.read(move |read| match read {
        Ok(bytes) => ui.take(generation, move || social_crop::decode(&bytes)),
        Err(e) => ui.not_taken(
            generation,
            format!(
                "{name} could not be read: {}.",
                crate::social_said::said_of_io(&e)
            ),
        ),
    });
}

/// Take the clipboard's picture as the new one, unless it has text, which
/// is pasted in the field the person is in. The clipboard is read off the
/// window's thread; Save waits for it.
fn paste(ui: ProfileUi) {
    let now = ui.generation.get();
    ui.pasting.update(|n| *n += 1);
    rinch::clipboard::paste_text_async(move |text| {
        if text.is_ok_and(|text| !text.is_empty()) {
            ui.pasting.update_send(|n| *n -= 1);
            return;
        }
        rinch::clipboard::paste_image_async(move |pasted| {
            rinch::run_on_main_thread(move || {
                ui.pasting.update(|n| *n -= 1);
                if ui.generation.get() == now && ui.actor.get().is_some() {
                    pasted_picture(ui, pasted);
                }
            });
        });
    });
}

fn pasted_picture(ui: ProfileUi, pasted: ClipboardResult<ImageData<'static>>) {
    match pasted {
        Ok(image) => {
            if let Some(generation) = ui.giving() {
                ui.take(generation, move || {
                    social_crop::from_pixels(
                        image.width as u32,
                        image.height as u32,
                        image.bytes.into_owned(),
                    )
                });
            }
        }
        // Neither text nor a picture: there is nothing to paste.
        Err(ClipboardError::ContentTypeMismatch) => {}
        Err(e) => ui.error.set(Some(crate::social_said::logged(
            &e,
            "The pasted picture could not be read from the clipboard.",
        ))),
    }
}

pub const CSS: &str = r#"
.profile-modal .rinch-modal { width: 520px; max-width: calc(100% - 32px); }
.social-profile { gap: 10px; }
.profile-top { display: flex; gap: 18px; align-items: flex-start; }
.profile-crop { width: 128px; height: 128px; position: relative; border-radius: 10px; overflow: hidden; flex-shrink: 0; background: var(--panel); cursor: grab; }
.profile-over { outline: 2px solid var(--accent); }
.profile-pic { position: absolute; }
.profile-whole { inset: 0; width: 128px; height: 128px; }
.profile-empty { position: absolute; inset: 0; display: flex; align-items: center; justify-content: center; color: var(--faint); font-size: 12px; }
.profile-ring { position: absolute; inset: 8px; border-radius: 50%; box-shadow: 0 0 0 40px rgba(0,0,0,.45); border: 2px solid #fff; pointer-events: none; }
.profile-fields { flex: 1; display: flex; flex-direction: column; gap: 10px; }
.profile-zoom { display: flex; gap: 8px; align-items: center; }
.profile-slider { width: 150px; flex-shrink: 0; }
.profile-zoom-hint { margin: 0; white-space: nowrap; }
"#;
