//! A composer, after the authoring mockup: where it posts (in a view's
//! "All", with ▾ to change it), the tray, the text, the buttons for the
//! common marks with ＋ to attach, and a foot with the keys and Send.
//! Enter sends and Shift+Enter starts a new line; Ctrl+V with a picture on
//! the clipboard attaches it; Escape stops editing.

use postrinch_commands::SocialPlaceInfo;
use postrinch_store::PlaceRef;
use rinch::prelude::*;
use rinch::{Effect, untracked};

use crate::social_compose::Composer;
use crate::social_compose_upload::WriteTo;
use crate::social_marks::{Mark, apply};
use crate::social_stream_load::place_label;
use crate::social_ui::{is_place, place_ref};
use crate::state::State;
use crate::ui::social_tray::social_tray;

/// Where a composer posts.
#[derive(Debug, Clone, PartialEq)]
pub struct Target {
    pub place: PlaceRef,
    /// The message a thread's composer answers.
    pub reply_to: Option<String>,
    /// What the text box says while empty: "Message # general".
    pub placeholder: String,
}

impl Target {
    pub fn write_to(&self) -> WriteTo {
        WriteTo {
            place: self.place.clone(),
            reply_to: self.reply_to.clone(),
        }
    }
}

#[component]
pub fn social_composer(
    state: State,
    composer: Composer,
    target: Memo<Option<Target>>,
    // The places ▾ offers, in a view's "All"; empty where the composer
    // posts to one place only.
    choices: Memo<Vec<SocialPlaceInfo>>,
) -> NodeHandle {
    // Files joining the tray go to this place, checked against its
    // account's provider.
    Effect::new(move || {
        let to = target.get().map(|t| t.write_to());
        composer.to.set(to);
    });
    let send = move || {
        if let Some(t) = target.get() {
            state.send_social(composer, &t.place, t.reply_to.as_deref());
        }
    };
    let field = rsx! {
        div { class: "scomp-text",
            Textarea {
                spellcheck: true,
                autosize: true,
                min_rows: Some(1),
                max_rows: Some(10),
                placeholder: {move || target.get().map(|t| t.placeholder).unwrap_or_default()},
                value_fn: move || composer.text.get(),
                oninput: move |v: String| composer.typed(v),
            }
        }
    };
    // ✎ goes on in the text box, after the message's last word.
    let editor = field.clone();
    Effect::new(move || {
        if composer.editing.get().is_none() {
            return;
        }
        if let Some(area) = editor.query_selector("textarea") {
            let end = untracked(|| composer.text.with(|t| t.encode_utf16().count()));
            area.focus();
            area.set_selection_range(end, end, SelectionDirection::Forward);
        }
    });
    let text_box = field.clone();
    let mark = std::rc::Rc::new(move |mark: Mark| {
        let Some(area) = text_box.query_selector("textarea") else {
            return;
        };
        let text = composer.text.get();
        let len = text.encode_utf16().count();
        let (start, end) = area
            .selection_range()
            .map_or((len, len), |(s, e, _)| (s, e));
        let (out, from, to) = apply(&text, start, end, mark);
        composer.typed(out);
        area.focus();
        area.set_selection_range(from, to, SelectionDirection::Forward);
    });
    let marks: Vec<NodeHandle> = Mark::ALL
        .iter()
        .map(|&(m, shown, title)| {
            let mark = mark.clone();
            rsx! { button { class: "scomp-mark", title: title, onclick: move || mark(m), {shown} } }
        })
        .collect();
    rsx! {
        div { class: "scomp",
            onkeydown: move |k: &KeyEventData| keys(composer, k, send),
            {to_line(__scope, state, composer, target, choices)}
            if composer.editing.get().is_some() {
                div { class: "scomp-editing",
                    span { "Editing your message" }
                    button { class: "scomp-link", onclick: move || composer.clear(), "Cancel" }
                }
            }
            div { class: "scomp-box",
                {social_tray(__scope, composer)}
                {field}
                div { class: "scomp-marks",
                    button { class: "scomp-mark", title: "Attach (or drop, or paste)", onclick: move || composer.pick(), "\u{ff0b}" }
                    {marks}
                }
            }
            div { class: "scomp-foot",
                span { {move || keys_line(composer.editing.get().is_some())} }
                span { class: "scomp-gap" }
                for (at, of) in composer.uploading() {
                    span { key: format!("{at} of {of}"), class: "scomp-up",
                        {format!("Uploading {at} of {of}\u{2026} ")}
                        b { "Send" }
                        " waits for it"
                    }
                }
                for error in composer.error.get() {
                    span { key: error.clone(), class: "scomp-error", {error.clone()} }
                }
                button { class: "scomp-send",
                    disabled: {move || target.get().is_none()},
                    onclick: send,
                    {move || if composer.editing.get().is_some() { "Save" } else { "Send" }}
                }
            }
        }
    }
}

/// What the foot says the keys do.
fn keys_line(editing: bool) -> &'static str {
    if editing {
        "Enter saves \u{b7} Shift+Enter for a new line"
    } else {
        "Enter sends \u{b7} Shift+Enter for a new line"
    }
}

/// The composer's own keys: Enter sends, Ctrl+V pastes a picture, Escape
/// stops editing. Others go on to the text box.
fn keys(composer: Composer, k: &KeyEventData, send: impl Fn()) -> bool {
    if !k.is_down() {
        return false;
    }
    match k.key.as_str() {
        "Enter" if !k.shift && !k.ctrl && !k.alt && !k.meta => {
            send();
            true
        }
        "v" | "V" if (k.ctrl || k.meta) && !k.alt => composer.paste_picture(),
        "Escape" if composer.editing.get().is_some() => {
            composer.clear();
            true
        }
        _ => false,
    }
}

/// "Posting to <place> ▾" in a view's "All": the place it posts to, and
/// the others it could.
#[component]
fn to_line(
    state: State,
    composer: Composer,
    target: Memo<Option<Target>>,
    choices: Memo<Vec<SocialPlaceInfo>>,
) -> NodeHandle {
    let open = Signal::new(false);
    let to = Memo::new(move || {
        let place = target.get()?.place;
        choices
            .get()
            .into_iter()
            .find(|p| is_place(p, &place))
            .map(|p| place_label(&p))
    });
    rsx! {
        div { class: "scomp-to",
            style: {move || if choices.get().is_empty() || composer.editing.get().is_some() { "display: none" } else { "" }},
            DropdownMenu {
                opened_fn: move || open.get(),
                on_close: move || open.set(false),
                position: "top-start",
                width: "260px",
                DropdownMenuTarget {
                    button { class: "scomp-to-button",
                        aria-haspopup: "menu",
                        onclick: move || open.update(|o| *o = !*o),
                        "Posting to "
                        b { {move || to.get().unwrap_or_default()} }
                        " \u{25be}"
                    }
                }
                DropdownMenuDropdown {
                    div { class: "order-menu", role: "menu", aria-label: "Post to",
                        for place in choices.get() {
                            div { key: format!("{}|{}", place.place.account, place.place.id),
                                class: "rinch-dropdown-menu__item",
                                role: "menuitem",
                                onclick: {
                                    let r = place_ref(&place);
                                    move || {
                                        composer.move_to(&r);
                                        state.social.stream.posting_to.set(Some(r.clone()));
                                        open.set(false);
                                    }
                                },
                                span { class: "rinch-dropdown-menu__item-label", {place_label(&place)} }
                            }
                        }
                    }
                }
            }
        }
    }
}

pub const CSS: &str = r#"
.scomp { border-top: 1px solid var(--line); padding: 10px 14px 12px; flex: none; }
.scomp-to { margin-bottom: 5px; }
.scomp-to-button { border: none; background: none; padding: 0; font-size: 12px; color: var(--muted); cursor: pointer; }
.scomp-to-button b { color: var(--ink-2); }
.scomp-editing { display: flex; gap: 10px; align-items: center; font-size: 12px; color: var(--muted); margin-bottom: 5px; }
.scomp-link { border: none; background: none; padding: 0; color: var(--accent); font-size: 12px; cursor: pointer; }
.scomp-box { border: 1px solid var(--field); border-radius: 10px; padding: 8px 10px 4px; background: var(--surface); }
.scomp-box:focus-within { border-color: var(--accent); box-shadow: 0 0 0 3px var(--accent-tint); }
.scomp-text .rinch-textarea__input { border: none; padding: 2px 0 6px; min-height: 24px; background: transparent; font-size: 14px; line-height: 1.2; box-shadow: none; }
.scomp-marks { display: flex; gap: 2px; color: var(--muted); font-size: 13px; }
.scomp-mark { border: none; background: none; color: var(--muted); padding: 3px 7px; border-radius: 4px; font-size: 13px; cursor: pointer; }
.scomp-mark:hover { background: var(--hover); }
.scomp-foot { display: flex; align-items: center; gap: 10px; font-size: 11.5px; color: var(--faint); margin-top: 6px; }
.scomp-foot b { color: var(--ink-2); }
.scomp-gap { flex: 1; }
.scomp-error { color: var(--trouble); }
.scomp-send { display: flex; align-items: center; justify-content: center; height: 28px; padding: 0 12px; border-radius: 6px; border: 0; background: var(--accent); color: #fff; font-size: 13px; font-weight: 600; cursor: pointer; }
.scomp-send[disabled] { opacity: .5; cursor: default; }
"#;
