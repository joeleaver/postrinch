//! The editor's bar, after the authoring mockup: Article | Memo, "To
//! <place> ▾ as @account", when the draft was last saved, and Discard,
//! Preview and Publish, Publish rightmost. ▾ lists only the places where
//! their account may post what is being written. Discard asks first, in
//! the bar as Mail's panels do; what went wrong is said there too.
//!
//! Editing a published post, its kind and place are fixed: the bar says
//! "Editing your article in <place> as @account · published <when>", when
//! the changes were last kept, and Discard changes, Preview and Save.
//! Once its time for edits is over, the bar says so, and Save is not
//! offered.

use postrinch_commands::SocialPlaceInfo;
use postrinch_store::ContentKind;
use rinch::prelude::*;

use crate::social_shown::{as_account, several_accounts};
use crate::social_stream_load::place_label;
use crate::social_stream_shown::{time_of, when_of};
use crate::social_ui::place_ref;
use crate::social_writer::Writer;
use crate::social_writer_places::{chat_only, info_of, places_for};
use crate::state::State;
use crate::ui::social_discard_ask::discard_ask;

#[component]
pub fn writer_bar(state: State) -> NodeHandle {
    let w = state.social.writer;
    let editing = Memo::new(move || w.is_editing());
    let saved = Memo::new(move || {
        let said = if editing.get() {
            "Changes kept"
        } else {
            "Draft saved"
        };
        w.saved
            .get()
            .map(|at| format!("{said} {}", time_of(at, crate::dates::now().time_zone())))
            .unwrap_or_default()
    });
    let asking = Memo::new(move || w.discarding.get());
    let ask = Memo::new(move || match (editing.get(), w.kind.get()) {
        (false, _) => "Discard this draft? It can\u{2019}t be undone.".to_owned(),
        (true, kind) => format!(
            "Discard your changes? The {} stays as published.",
            kind_word(kind)
        ),
    });
    let keep = Memo::new(move || {
        if editing.get() {
            "Keep editing"
        } else {
            "Keep writing"
        }
    });
    let discard = Memo::new(move || {
        if editing.get() {
            "Discard changes"
        } else {
            "Discard"
        }
    });
    let choosing = Memo::new(move || !asking.get() && !editing.get());
    let fixed = Memo::new(move || !asking.get() && editing.get());
    let buttons = Memo::new(move || !asking.get());
    rsx! {
        div { class: "swr-bar",
            div { style: {move || shown(choosing.get())},
                div { class: "swr-seg", role: "radiogroup", aria-label: "Kind",
                    {kind_button(__scope, w, ContentKind::Article, "Article")}
                    {kind_button(__scope, w, ContentKind::Memo, "Memo")}
                }
                {to_line(__scope, state)}
            }
            div { style: {move || shown(fixed.get())},
                {edit_line(__scope, state)}
            }
            span { class: "swr-gap" }
            for error in w.error.get() {
                span { key: error.clone(), class: "swr-error", role: "alert", {error.clone()} }
            }
            for ended in w.ended.get() {
                span { key: ended.clone(), class: "swr-ended", role: "status", {ended.clone()} }
            }
            div { class: "swr-ask",
                style: {move || if asking.get() { "" } else { "display: none" }},
                {discard_ask(__scope, ask, keep, discard, move || w.discarding.set(false), move || w.discard())}
            }
            div { style: {move || shown(buttons.get())},
                span { class: "swr-saved", {move || saved.get()} }
                button { class: "social-btn", onclick: move || w.discarding.set(true),
                    {move || discard.get()}
                }
                button { class: "social-btn", onclick: move || state.preview_post(), "Preview" }
                button { class: "social-btn filled", onclick: move || state.publish_post(),
                    disabled: {move || w.ended.with(Option::is_some)},
                    {move || if editing.get() { "Save" } else { "Publish" }}
                }
            }
        }
    }
}

/// The style of what the bar shows only while `on`.
fn shown(on: bool) -> &'static str {
    if on {
        "display: contents"
    } else {
        "display: none"
    }
}

/// What a post of `kind` is called in a sentence.
pub fn kind_word(kind: ContentKind) -> &'static str {
    match kind {
        ContentKind::Article => "article",
        _ => "memo",
    }
}

/// "Editing your article in <place> as @account · published <when>": a
/// post being edited stays the kind it is, where it is.
#[component]
fn edit_line(state: State) -> NodeHandle {
    let w = state.social.writer;
    let known = Memo::new(move || w.known_places(state));
    let place = Memo::new(move || {
        let to = w.to.get()?;
        info_of(&known.get(), &to).map(place_label).or(Some(to.id))
    });
    let published = Memo::new(move || {
        let created = w.editing.with(|e| e.as_ref().map(|e| e.message.created));
        let when = created.map(|at| when_of(at, &crate::dates::now()));
        format!(
            "{} \u{b7} published {}",
            as_account(&w.account.get()),
            when.unwrap_or_default()
        )
    });
    rsx! {
        div { class: "swr-editing",
            span { class: "swr-editing-kind", {move || format!("Editing your {}", kind_word(w.kind.get()))} }
            span { class: "swr-editing-where",
                "in "
                b { {move || place.get().unwrap_or_default()} }
                span { class: "swr-as", {move || published.get()} }
            }
        }
    }
}

/// One half of Article | Memo.
fn kind_button(
    __scope: &mut RenderScope,
    w: Writer,
    kind: ContentKind,
    label: &'static str,
) -> NodeHandle {
    rsx! {
        button {
            class: {move || if w.kind.get() == kind { "swr-kind on" } else { "swr-kind" }},
            role: "radio",
            aria-checked: {move || (w.kind.get() == kind).to_string()},
            onclick: move || w.set_kind(kind),
            {label}
        }
    }
}

/// "To <place> ▾ as @account", and the places ▾ offers.
#[component]
fn to_line(state: State) -> NodeHandle {
    let w = state.social.writer;
    // Until every place is loaded, the view's own say where it goes.
    let known = Memo::new(move || w.known_places(state));
    let offered = Memo::new(move || places_for(&known.get(), w.kind.get()));
    let place = Memo::new(move || {
        let to = w.to.get()?;
        info_of(&known.get(), &to).cloned()
    });
    let several = Memo::new(move || {
        let offered = offered.get();
        several_accounts(offered.iter().map(|p| p.place.account.as_str()))
    });
    let what = Memo::new(move || match w.kind.get() {
        ContentKind::Article => "articles",
        _ => "memos",
    });
    let notes = Memo::new(move || {
        let view = state.social.open_places();
        chat_only(&view)
    });
    rsx! {
        div { class: "swr-to",
            DropdownMenu {
                opened_fn: move || w.picking.get(),
                on_close: move || w.picking.set(false),
                position: "bottom-start",
                width: "330px",
                DropdownMenuTarget {
                    button { class: "swr-to-button",
                        aria-haspopup: "menu",
                        onclick: move || w.picking.update(|o| *o = !*o),
                        {move || if place.get().is_some() { "To " } else { "Choose where it goes" }}
                        b { {move || place.get().map(|p| place_label(&p)).unwrap_or_default()} }
                        " \u{25be}"
                        span { class: "swr-as", {move || as_account(&w.account.get())} }
                    }
                }
                DropdownMenuDropdown {
                    div { class: "order-menu", role: "menu", aria-label: "Where it goes",
                        div { class: "swr-menu-hint", {move || format!("Places where you may post {}", what.get())} }
                        if offered.get().is_empty() {
                            div { class: "swr-menu-hint", {move || format!("None of your places takes {} yet.", what.get())} }
                        }
                        for p in offered.get() {
                            div { key: format!("{}|{}", p.place.account, p.place.id),
                                {choice(__scope, w, p.clone(), several)}
                            }
                        }
                        for note in notes.get() {
                            div { key: note.clone(), class: "swr-menu-note", {note.clone()} }
                        }
                    }
                }
            }
        }
    }
}

/// A place ▾ offers.
fn choice(
    __scope: &mut RenderScope,
    w: Writer,
    p: SocialPlaceInfo,
    several: Memo<bool>,
) -> NodeHandle {
    let r = place_ref(&p);
    let chosen = r.clone();
    let account = p.place.account.clone();
    rsx! {
        div {
            class: {move || {
                let on = w.to.with(|t| t.as_ref().is_some_and(|t| crate::social_edit::same_place(t, &chosen)));
                if on { "rinch-dropdown-menu__item swr-on" } else { "rinch-dropdown-menu__item" }
            }},
            role: "menuitem",
            onclick: move || w.choose(r.clone()),
            span { class: "rinch-dropdown-menu__item-label", {place_label(&p)} }
            if several.get() {
                small { class: "swr-as", {as_account(&account)} }
            }
        }
    }
}

pub const CSS: &str = r#"
.swr-bar { display: flex; align-items: center; gap: 8px; padding: 10px 16px; border-bottom: 1px solid var(--line-soft); flex: none; }
.swr-seg { display: flex; border: 1px solid var(--field); border-radius: 7px; overflow: hidden; flex: none; }
.swr-kind { border: 0; background: var(--surface); color: var(--ink-2); padding: 4px 14px; font: inherit; font-size: 13px; cursor: pointer; }
.swr-kind.on { background: var(--accent-tint); color: var(--accent-ink); font-weight: 600; }
.swr-to { margin-left: 4px; min-width: 0; }
.swr-to-button { border: none; background: none; padding: 0; font: inherit; font-size: 13px; color: var(--muted); cursor: pointer; white-space: nowrap; }
.swr-to-button b { color: var(--ink); }
.swr-as { color: var(--faint); margin-left: 6px; }
.swr-on { background: var(--accent-tint); }
.swr-menu-hint { padding: 2px 12px 6px; font-size: 12px; color: var(--muted); }
.swr-menu-note { padding: 6px 12px 2px; font-size: 12px; color: var(--muted); border-top: 1px solid var(--line-soft); }
.swr-gap { flex: 1; }
.swr-saved { color: var(--faint); font-size: 12px; white-space: nowrap; }
.swr-error { color: var(--trouble); font-size: 12.5px; min-width: 0; }
.swr-ended { color: var(--muted); font-size: 12.5px; min-width: 0; }
.swr-editing { display: flex; align-items: baseline; gap: 10px; min-width: 0; white-space: nowrap; }
.swr-editing-kind { font-size: 11px; text-transform: uppercase; letter-spacing: .04em; color: var(--faint); }
.swr-editing-where { font-size: 13px; color: var(--muted); }
.swr-editing-where b { color: var(--ink); }
"#;
