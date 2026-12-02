//! The compose dialog, after the Compose and Confirm mockups: From, To,
//! Cc, Bcc, Subject and the text, with Send, Keep as draft and Discard.
//! An agent's proposal shows its banner, its reason and who is outside
//! the account's domain, and goes only when the person presses Send. The
//! buttons are in the dialog's footer, which stays put as a long draft
//! scrolls. Closing it any other way (×, Escape, the backdrop) loses
//! nothing: with something written it asks first (`compose_close.rs`).
//! So does opening another message over one with changes (Write, Reply,
//! Edit draft, an agent's message): the other waits for the answer.

use postrinch_model::{Draft, DraftAttachment, EmailAddress, format_mailboxes, parse_mailboxes};
use rinch::core::reactive::on_cleanup;
use rinch::prelude::*;
use rinch::untracked;

use crate::state::State;
use crate::ui::compose_close::close_question;
use crate::ui::compose_files::{self, attached_files};
use crate::ui::icons::{Icon, icon};
use crate::writing::Compose;

/// The open form's fields, for the buttons in the dialog's footer, which
/// stays put under the fields as they scroll.
#[derive(Clone)]
pub struct Form {
    /// The opening of the dialog it belongs to.
    pub(crate) opening: u64,
    draft: Draft,
    from: Signal<String>,
    to: Signal<String>,
    cc: Signal<String>,
    bcc: Signal<String>,
    pub(super) subject: Signal<String>,
    body: Signal<String>,
    files: Signal<Vec<DraftAttachment>>,
}

impl Form {
    /// The draft as the form now has it, or why it does not read.
    pub(super) fn current(&self) -> Result<Draft, String> {
        let mut out = self.draft.clone();
        out.account = EmailAddress::parse(&self.from.get())
            .map_err(|_| "Choose an account to send from.".to_owned())?;
        out.to = parse_mailboxes(&self.to.get()).map_err(|e| format!("To: {e}."))?;
        out.cc = parse_mailboxes(&self.cc.get()).map_err(|e| format!("Cc: {e}."))?;
        out.bcc = parse_mailboxes(&self.bcc.get()).map_err(|e| format!("Bcc: {e}."))?;
        out.subject = self.subject.get();
        out.body = self.body.get();
        out.attachments = self.files.get();
        Ok(out)
    }

    /// Whether anything differs from what the form opened with, as typed.
    pub(crate) fn changed(&self) -> bool {
        let d = &self.draft;
        self.from.get() != d.account.to_string()
            || self.to.get() != format_mailboxes(&d.to)
            || self.cc.get() != format_mailboxes(&d.cc)
            || self.bcc.get() != format_mailboxes(&d.bcc)
            || self.subject.get() != d.subject
            || self.body.get() != d.body
            || self.files.get() != d.attachments
    }
}

/// Send what the open form holds, or keep it as a draft; or say why the
/// form does not read.
pub(super) fn send_or_keep(state: State, open: Signal<Option<Form>>, send: bool) {
    let Some(form) = open.get() else {
        return;
    };
    match form.current() {
        Ok(d) if send => state.send_composed(d),
        Ok(d) => state.keep_composed(d),
        Err(e) => state.compose_error.set(Some(e)),
    }
}

/// The dialog's ×, Escape or a click on its backdrop: it closes when
/// nothing would be lost, and asks first otherwise.
pub(super) fn close_or_ask(state: State, asking: Signal<Option<u64>>) {
    if state.composed_changed() {
        asking.set(state.composing.with(|c| c.as_ref().map(|c| c.opening)));
    } else {
        state.close_composed();
    }
}

/// The footer's Discard: it throws the message away at once when nothing
/// would be lost (an unchanged draft stays where it was kept), and asks
/// first when something was written or the message is an agent's proposal,
/// which goes with it.
pub(super) fn discard_or_ask(state: State, asking: Signal<Option<u64>>) {
    let proposed = state
        .composing
        .with(|c| c.as_ref().is_some_and(|c| c.proposal.is_some()));
    if proposed || state.composed_changed() {
        asking.set(state.composing.with(|c| c.as_ref().map(|c| c.opening)));
    } else {
        state.discard_composed();
    }
}

#[component]
pub fn compose_dialog(state: State) -> NodeHandle {
    let open = state.composer.form;
    let act = move |send: bool| send_or_keep(state, open, send);
    // Which opening of the dialog closing is asking about: a message
    // opened since is not the one it asked about.
    let asking: Signal<Option<u64>> = Signal::new(None);
    // The confirming button last, on the right; the rest before it.
    let footer: SectionRenderer = std::rc::Rc::new(move |__scope| {
        rsx! {
            div { class: "compose-footer",
                Button { variant: "subtle", color: "red", size: "sm", onclick: move || discard_or_ask(state, asking), "Discard" }
                button {
                    class: "compose-attach",
                    onclick: move || {
                        if let Some(form) = open.get() {
                            compose_files::pick(state, form.files);
                        }
                    },
                    {icon(__scope, Icon::Paperclip)}
                    span { "Attach…" }
                }
                span { class: "compose-footer-gap" }
                Button { variant: "default", size: "sm", onclick: move || act(false), "Keep as draft" }
                // Off while the files are more than Gmail sends (a keyed
                // loop, as a Button's `disabled` is read once).
                for over in std::iter::once(open.get().is_some_and(|f| compose_files::too_large(&f.files.get()))) {
                    span { key: over.to_string(), class: "compose-send",
                        Button { variant: "filled", size: "sm", disabled: over, onclick: move || act(true), "Send" }
                    }
                }
            }
        }
    });
    rsx! {
        div { class: "compose-dialogs",
        Modal {
            opened_fn: move || state.composing.get().is_some(),
            onclose: move || close_or_ask(state, asking),
            title: "",
            size: "xl",
            // The confirming button last, on the right; the rest before it.
            footer: Some(footer),
            // Keyed on each opening, so every draft starts the form afresh
            // (rinch#2105: a loop, not `if let`).
            for compose in state.composing.get() {
                div { key: compose.opening.to_string(),
                    {form(__scope, state, compose.clone(), open)}
                }
            }
        }
        {close_question(__scope, state, asking)}
        }
    }
}

#[component]
fn form(state: State, compose: Compose, open: Signal<Option<Form>>) -> NodeHandle {
    let draft = compose.draft.clone();
    let from = Signal::new(draft.account.to_string());
    let to = Signal::new(format_mailboxes(&draft.to));
    let cc = Signal::new(format_mailboxes(&draft.cc));
    let bcc = Signal::new(format_mailboxes(&draft.bcc));
    // Cc and Bcc wait behind links on the To line, unless the draft has them.
    let show_cc = Signal::new(!draft.cc.is_empty());
    let show_bcc = Signal::new(!draft.bcc.is_empty());
    let subject = Signal::new(draft.subject.clone());
    let body = Signal::new(draft.body.clone());
    let files = Signal::new(draft.attachments.clone());
    let dragging = Signal::new(false);
    let fields = Form {
        opening: compose.opening,
        draft: draft.clone(),
        from,
        to,
        cc,
        bcc,
        subject,
        body,
        files,
    };
    open.set(Some(fields.clone()));
    // Its fields go with it: none is read once it is closed.
    let opening = compose.opening;
    on_cleanup(move || {
        if untracked(|| open.with(|f| f.as_ref().is_some_and(|f| f.opening == opening))) {
            open.set(None);
        }
    });
    let accounts: Vec<SelectOption> = state.sidebar.with(|s| {
        s.as_ref()
            .map(|s| {
                s.accounts
                    .iter()
                    .map(|a| {
                        SelectOption::new(
                            a.account.address.to_string(),
                            a.account.address.to_string(),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default()
    });
    let outside = Memo::new(move || outside_line(&fields.current()));
    let proposal = compose.draft.proposal.clone();
    let banner = proposal.as_ref().map(|_| {
        let title = compose.title.clone();
        rsx! {
            div { class: "compose-banner",
                span { class: "compose-banner-title", {title} }
                span { "Change anything you like. It goes only when you press Send." }
            }
        }
    });
    let reason = proposal
        .as_ref()
        .and_then(|p| p.reason.clone())
        .map(|reason| {
            rsx! {
                div { class: "compose-aside",
                    span { class: "compose-aside-title", "The agent\u{2019}s reason, in its words" }
                    span { class: "compose-reason", {reason} }
                }
            }
        });
    let heading = (proposal.is_none()).then(|| {
        let title = compose.title.clone();
        rsx! { h2 { class: "dialog-title", {title} } }
    });
    rsx! {
        // Files dropped anywhere on the form are attached; while they are
        // dragged over it, it says so.
        div { class: "compose",
            onfiledragenter: move || dragging.set(true),
            onfiledragleave: move || dragging.set(false),
            ondropfiles: move |dropped: Vec<rinch::file::LocalFile>| {
                dragging.set(false);
                compose_files::attach(state, files, dropped);
            },
            div { class: "compose-drop",
                style: {move || if dragging.get() { "" } else { "display: none" }},
                {icon(__scope, Icon::Paperclip)}
                span { class: "compose-drop-title", "Drop to attach" }
            }
            {banner}
            {heading}
            div { class: "compose-fields",
                div { class: "compose-row",
                    span { class: "compose-label", "From" }
                    Select { data: accounts, value_fn: move || from.get(), onchange: move |v: String| from.set(v) }
                }
                div { class: "compose-row",
                    span { class: "compose-label", "To" }
                    TextInput { spellcheck: false, value_fn: move || to.get(), oninput: move |v: String| to.set(v) }
                    if !show_cc.get() {
                        button { class: "compose-more", onclick: move || show_cc.set(true), "Cc" }
                    }
                    if !show_bcc.get() {
                        button { class: "compose-more", onclick: move || show_bcc.set(true), "Bcc" }
                    }
                }
                if show_cc.get() {
                    {field(__scope, "Cc", "", false, cc)}
                }
                if show_bcc.get() {
                    {field(__scope, "Bcc", "", false, bcc)}
                }
                {field(__scope, "", "Subject", true, subject)}
            }
            Textarea {
                spellcheck: true,
                autosize: true,
                min_rows: Some(14),
                max_rows: Some(28),
                value_fn: move || body.get(),
                oninput: move |v: String| body.set(v),
            }
            {attached_files(__scope, files)}
            div { class: "compose-warn",
                style: {move || if outside.get().is_empty() { "display: none".to_owned() } else { String::new() }},
                {move || outside.get()}
            }
            {reason}
            for error in state.compose_error.get() {
                p { key: error.clone(), class: "agent-warn", {error.clone()} }
            }
        }
    }
}

/// One line of the compose form. `spellcheck` is on for words people
/// write (the subject), off for addresses.
#[component]
fn field(
    label: &'static str,
    placeholder: &'static str,
    spellcheck: bool,
    value: Signal<String>,
) -> NodeHandle {
    rsx! {
        div { class: "compose-row",
            span { class: "compose-label", {label} }
            TextInput { spellcheck: spellcheck, placeholder: placeholder, value_fn: move || value.get(), oninput: move |v: String| value.set(v) }
        }
    }
}

/// Who the draft goes to outside the sending account's domain.
fn outside_line(draft: &Result<Draft, String>) -> String {
    let Ok(draft) = draft else {
        return String::new();
    };
    let domain = draft.account.domain().to_owned();
    let names: Vec<String> = draft
        .recipients()
        .filter(|m| m.address.domain() != domain)
        .map(|m| m.display_name())
        .collect();
    match names.len() {
        0 => String::new(),
        1 => format!("{} is outside {domain}.", names[0]),
        _ => format!("{} are outside {domain}.", names.join(", ")),
    }
}

pub const CSS: &str = r#"
.compose { position: relative; display: flex; flex-direction: column; gap: 12px; }
.compose-drop {
    position: absolute; left: 0; right: 0; top: 0; bottom: 0;
    z-index: 5;
    display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 10px;
    border: 2px dashed var(--accent);
    border-radius: 10px;
    background: var(--accent-tint);
    color: var(--accent-ink);
}
.compose-drop svg { width: 34px; height: 34px; }
.compose-drop-title { font-size: 15px; font-weight: 600; }
.compose-banner {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 10px 14px;
    border-radius: 8px;
    background: var(--warn-bg);
    color: var(--trouble);
    font-size: 13px;
}
.compose-banner-title { font-size: 15px; font-weight: 600; color: var(--ink); }
.compose-fields { display: flex; flex-direction: column; }
/* Flat lines, not boxes: the fields show only as text on rules. */
.compose-row { display: flex; align-items: center; gap: 10px; height: 34px; border-bottom: 1px solid var(--line-soft); }
.compose-row > .rinch-text-input, .compose-row > .rinch-select { flex: 1; }
.compose-label { width: 44px; flex: none; color: var(--muted); font-size: 13px; }
.compose-row .rinch-text-input__input, .compose-row .rinch-select__input {
    height: 32px; min-height: 32px; padding: 0 4px; border: none; border-radius: 0;
    background: transparent; font-size: 14px;
}
.compose-more {
    height: 24px; padding: 0 6px; border: none; border-radius: 5px;
    background: transparent; color: var(--muted); font-size: 13px; cursor: pointer;
}
.compose-more:hover { background: var(--hover); color: var(--accent); }
.compose-warn { padding: 8px 12px; border-radius: 8px; background: var(--warn-bg); color: var(--trouble); font-size: 13px; }
.compose-aside { display: flex; flex-direction: column; gap: 4px; padding: 10px 14px; border-radius: 8px; background: var(--panel); }
.compose-aside-title { font-size: 12px; font-weight: 600; letter-spacing: 0.04em; text-transform: uppercase; color: var(--muted); }
.compose-reason { font-family: 'IBM Plex Mono', monospace; font-size: 13px; color: var(--ink-2); line-height: 1.5; }
/* Discard on the left of the footer, the rest on the right. */
.compose-footer { flex: 1; display: flex; align-items: center; gap: 10px; }
.compose-footer-gap { flex: 1; }
"#;
