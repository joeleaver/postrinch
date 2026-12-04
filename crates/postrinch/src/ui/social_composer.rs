//! A composer, after the authoring mockup: where it posts (in a view's
//! "All", with ▾ to change it, and as which account where the view's places
//! are several accounts'), or what it answers under a post in the reader
//! ("Reply to Tomás's article · as @account"), the tray, the text, the buttons for the
//! common marks with ＋ to attach, and a foot with the keys and Send.
//! Enter sends and Shift+Enter starts a new line; Ctrl+V with a picture on
//! the clipboard attaches it; Escape cancels editing, asking first when
//! the message was changed (ui/social_stop_edit.rs).

use postrinch_commands::SocialPlaceInfo;
use rinch::prelude::*;
use rinch::{Effect, untracked};

use crate::social_compose::{Composer, WriteTo};
use crate::social_marks::{Mark, apply};
use crate::social_shown::{as_account, several_accounts};
use crate::social_stream_load::place_label;
use crate::social_ui::place_ref;
use crate::state::State;
use crate::ui::social_composer_reply::{Replying, replying_line};
use crate::ui::social_proposal_banner::social_proposal_banner;
use crate::ui::social_stop_edit::social_stop_edit;
use crate::ui::social_tray::social_tray;

/// Where a composer posts.
#[derive(Debug, Clone, PartialEq)]
pub struct Target {
    pub to: WriteTo,
    /// The place, as "Posting to" names it: "Rust Audio › # general".
    pub label: String,
    /// What the text box says while empty: "Message # general".
    pub placeholder: String,
    /// The post it answers, under a post in the reader.
    pub answering: Option<Answering>,
    /// The message it answers, chosen with ↩ in a stream that shows
    /// replies at their own time (ui/social_composer_reply.rs).
    pub replying: Option<Replying>,
}

/// The post a reply answers, as its composer names it.
#[derive(Debug, Clone, PartialEq)]
pub struct Answering {
    /// Its author's name; `None` for the person's own post.
    pub author: Option<String>,
    /// What it is: "article", "memo".
    pub kind: &'static str,
}

impl Answering {
    /// What the line names the post after "Reply to ": the author's name
    /// in bold, then the rest ("'s article"); "your article" for one's own.
    pub fn line(&self) -> (Option<String>, String) {
        match &self.author {
            Some(name) => (Some(name.clone()), format!("\u{2019}s {}", self.kind)),
            None => (None, format!("your {}", self.kind)),
        }
    }
}

/// Where a composer posts, and whether it shows.
#[derive(Clone, Copy)]
pub struct Targets {
    /// Where what is being written goes: where it was begun for, else the
    /// default.
    pub target: Memo<Option<Target>>,
    /// Whether the composer shows: there is somewhere to post, or a message
    /// being edited, which needs nowhere.
    pub mounted: Memo<bool>,
}

impl Targets {
    /// `default` is where the next message would go, and `named` names a
    /// place something was begun for.
    pub fn new(
        composer: Composer,
        default: Memo<Option<Target>>,
        named: impl Fn(&WriteTo) -> Target + 'static,
    ) -> Self {
        let target = Memo::new(move || match composer.place.get() {
            Some(to) => Some(
                default
                    .get()
                    .filter(|t| t.to == to)
                    .unwrap_or_else(|| named(&to)),
            ),
            None => default.get(),
        });
        let mounted = Memo::new(move || target.get().is_some() || composer.editing.get().is_some());
        Self { target, mounted }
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
    let send = move || state.send_social(composer);
    let field = rsx! {
        div { class: "scomp-text",
            onkeydown: move |k: &KeyEventData| text_keys(composer, k, send),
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
    // ↩ on a message puts the keys in the text box.
    let asked = field.clone();
    Effect::new(move || {
        if composer.focus.get() == 0 {
            return;
        }
        if let Some(area) = asked.query_selector("textarea") {
            area.focus();
        }
    });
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
    let tray_text = field.clone();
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
            onkeydown: move |k: &KeyEventData| keys(composer, k),
            {to_line(__scope, state, composer, target, choices)}
            {answer_line(__scope, composer, target)}
            {replying_line(__scope, composer, target)}
            if composer.editing.get().is_some() {
                div { class: "scomp-editing",
                    span { "Editing your message" }
                    button { class: "scomp-link", onclick: move || composer.cancel_edit(), "Cancel" }
                }
            }
            {social_stop_edit(__scope, composer)}
            {social_proposal_banner(__scope, state, composer.draft, "Send")}
            div { class: "scomp-box",
                {social_tray(__scope, composer, tray_text.clone())}
                {field}
                div { class: "scomp-marks",
                    button { class: "scomp-mark", title: "Attach (or drop, or paste)", onclick: move || composer.pick(), "\u{ff0b}" }
                    {marks}
                }
            }
            div { class: "scomp-foot",
                span { {move || keys_line(composer.editing.get().is_some())} }
                span { class: "scomp-gap" }
                if composer.joining.get() > 0 {
                    span { class: "scomp-up", "Attaching\u{2026}" }
                }
                for (at, of) in composer.uploading() {
                    span { key: format!("{at} of {of}"), class: "scomp-up",
                        {format!("Uploading {at} of {of}\u{2026}")}
                    }
                }
                for error in composer.error.get() {
                    span { key: error.clone(), class: "scomp-error", {error.clone()} }
                }
                button { class: "scomp-send",
                    disabled: {move || target.get().is_none() && composer.editing.get().is_none()},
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

/// The text box's own keys: Enter sends, and Ctrl+V also pastes a picture
/// (with Shift, text alone). Others go on to the text box.
fn text_keys(composer: Composer, k: &KeyEventData, send: impl Fn()) -> bool {
    if !k.is_down() {
        return false;
    }
    match k.key.as_str() {
        "Enter" if !k.shift && !k.ctrl && !k.alt && !k.meta => {
            send();
            true
        }
        "v" | "V" if (k.ctrl || k.meta) && !k.alt && !k.shift => {
            composer.paste_picture();
            // The text box pastes any text itself.
            false
        }
        _ => false,
    }
}

/// The whole composer's: Escape cancels editing, as Cancel does. While
/// that asks, Escape is the question's, and keeps editing.
fn keys(composer: Composer, k: &KeyEventData) -> bool {
    let cancels = k.is_down()
        && k.key == "Escape"
        && composer.editing.with(Option::is_some)
        && !composer.stopping.get();
    if cancels {
        composer.cancel_edit();
    }
    cancels
}

/// "Reply to <b>Tomás</b>'s article · as @account", under a post.
#[component]
fn answer_line(composer: Composer, target: Memo<Option<Target>>) -> NodeHandle {
    let line = Memo::new(move || {
        let t = target.get()?;
        let (name, rest) = t.answering?.line();
        Some((name, rest, as_account(&t.to.place.account)))
    });
    rsx! {
        div { class: "scomp-to scomp-answering",
            style: {move || if line.get().is_none() || composer.editing.get().is_some() { "display: none" } else { "" }},
            "Reply to "
            b { {move || line.get().and_then(|l| l.0).unwrap_or_default()} }
            {move || line.get().map(|l| l.1).unwrap_or_default()}
            span { class: "scomp-as", {move || line.get().map(|l| format!("\u{b7} {}", l.2)).unwrap_or_default()} }
        }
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
    let to = Memo::new(move || target.get().map(|t| t.label));
    // Two accounts in one group post to the same channels.
    let several = Memo::new(move || {
        let choices = choices.get();
        several_accounts(choices.iter().map(|p| p.place.account.as_str()))
    });
    let as_whom = Memo::new(move || match target.get() {
        Some(t) if several.get() => as_account(&t.to.place.account),
        _ => String::new(),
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
                        span { class: "scomp-as", {move || as_whom.get()} }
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
                                        state.post_social_to(composer.key.get(), r.clone());
                                        open.set(false);
                                    }
                                },
                                span { class: "rinch-dropdown-menu__item-label", {place_label(&place)} }
                                if several.get() {
                                    small { class: "scomp-as", {as_account(&place.place.account)} }
                                }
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
.scomp-as { color: var(--faint); margin-left: 6px; }
.scomp-answering { font-size: 12px; color: var(--muted); }
.scomp-answering b { color: var(--ink-2); }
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
