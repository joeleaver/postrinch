//! The compose form's To, Cc and Bcc lines, after the Recipient Suggestions
//! mockup: as an address is typed, the people mail was from or to who
//! match it are offered in a list under the line, those written to most
//! first (postrinch-store's people_written.rs). ↓ and ↑ move through it,
//! Enter or Tab picks, Esc closes it, and so does leaving the line; a click
//! picks too. Picking writes `Name <address>, ` in place of what was typed
//! (recipient_line.rs). A paste opens no list, and a pasted list is tidied
//! into the line's form. People already on the message are not offered.
//!
//! The people are found as search's pickers find them, on the loader's
//! thread (`State::people_find`, `State::people`).

use postrinch_commands::PersonEntry;
use rinch::Effect;
use rinch::prelude::*;
use rinch::untracked;

use crate::recipient_line::{all_on_line, on_line, pasted, pick, tidy, typing};
use crate::state::{PeopleFind, State};

/// How many people the list holds at most.
const SHOWN: usize = 20;

/// The form's other two recipient lines: who is on them is not offered.
pub(super) type Others = [Signal<String>; 2];

/// One line's list: whether it may show, and the row picked by Enter.
#[derive(Clone, Copy)]
struct Suggesting {
    /// Typing opens it; Esc, a pick, a paste or leaving the line close it.
    open: Signal<bool>,
    /// The highlighted row, kept within the list when read through
    /// [`Suggesting::highlighted`].
    on: Signal<usize>,
    offers: Memo<Vec<PersonEntry>>,
}

impl Suggesting {
    fn highlighted(self) -> Option<usize> {
        let n = self.offers.get().len();
        (n > 0).then(|| self.on.get().min(n - 1))
    }
}

/// A recipient line: its label, the field, `more` beside it (the To line's
/// Cc and Bcc), and the people offered.
pub(super) fn recipient_line(
    __scope: &mut RenderScope,
    state: State,
    label: &'static str,
    value: Signal<String>,
    others: Others,
    more: Option<NodeHandle>,
) -> NodeHandle {
    let open = Signal::new(false);
    let on = Signal::new(0);
    let offers = Memo::new(move || {
        if !open.get() {
            return Vec::new();
        }
        let line = value.get();
        let part = typing(&line).to_owned();
        let taken = taken(&line, others);
        state
            .people
            .with(|(found_by, people)| offered(&part, found_by, people, &taken))
    });
    let s = Suggesting { open, on, offers };
    let field = rsx! {
        div { class: "compose-row rcpt",
            onkeydown: move |k: &KeyEventData| keys(s, value, k),
            onfocusout: move || open.set(false),
            span { class: "compose-label", {label} }
            TextInput {
                spellcheck: false,
                value_fn: move || value.get(),
                oninput: move |v: String| typed(state, s, value, others, v),
            }
            {more}
            div { class: "rcpt-list", role: "listbox",
                style: {move || if offers.get().is_empty() { "display: none" } else { "" }},
                for person in offers.get() {
                    div { key: person.address.clone(),
                        {row(__scope, s, value, person.clone())}
                    }
                }
            }
        }
    };
    // The highlighted row stays in sight as the keys move it.
    let list = field.query_selector(".rcpt-list");
    // A press on the list leaves the keyboard in the field (rinch's
    // `data-nofocus`), so after a pick by pointer typing goes on, as after
    // the keys', and the field's focusout does not close the list first.
    if let Some(list) = &list {
        list.set_attribute("data-nofocus", "");
    }
    Effect::new(move || {
        s.highlighted();
        if let Some(row) = list.as_ref().and_then(|l| l.query_selector(".rcpt-opt.on")) {
            row.scroll_into_view();
        }
    });
    field
}

/// Who is offered for `part`, the address being typed, from `people`, found
/// by `found_by`: those found by it, or, while the people for what was
/// typed since are being found, those found by its start who still match,
/// so the list does not empty and fill at each key. Never anyone `taken`.
pub(crate) fn offered(
    part: &str,
    found_by: &str,
    people: &[PersonEntry],
    taken: &[String],
) -> Vec<PersonEntry> {
    let part = part.to_lowercase();
    let found_by = found_by.trim().to_lowercase();
    if part.is_empty() || found_by.is_empty() || !part.starts_with(&found_by) {
        return Vec::new();
    }
    people
        .iter()
        .filter(|p| !taken.contains(&p.address))
        .filter(|p| {
            p.address.contains(&part)
                || p.name
                    .as_deref()
                    .is_some_and(|n| n.to_lowercase().contains(&part))
        })
        .take(SHOWN)
        .cloned()
        .collect()
}

/// Who is on the message already, with `line` this line: on it but the
/// address being typed, and all on the `others`.
fn taken(line: &str, others: Others) -> Vec<String> {
    let mut taken = on_line(line);
    taken.extend(others.iter().flat_map(|l| all_on_line(&l.get())));
    taken
}

/// The field changed to `now`: a paste is tidied and opens nothing; a
/// keystroke opens the list on its first row, and finds people for the
/// address being typed.
fn typed(state: State, s: Suggesting, value: Signal<String>, others: Others, now: String) {
    let before = untracked(|| value.get());
    if pasted(&before, &now) {
        value.set(tidy(&now));
        s.open.set(false);
        return;
    }
    let part = typing(&now).to_owned();
    // Those on the message are left out by the store, so they never fill
    // the people it finds (as on a reply to everyone at a domain).
    let except = untracked(|| taken(&now, others));
    value.set(now);
    s.on.set(0);
    s.open.set(true);
    if !part.is_empty() {
        state.people_find.set(PeopleFind { part, except });
    }
}

/// The list's keys, while it shows; any other time the field's own.
fn keys(s: Suggesting, value: Signal<String>, k: &KeyEventData) -> bool {
    if !k.is_down() {
        return false;
    }
    let Some(on) = untracked(|| s.highlighted()) else {
        return false;
    };
    let last = untracked(|| s.offers.get().len()) - 1;
    match k.key.as_str() {
        "ArrowDown" => s.on.set((on + 1).min(last)),
        "ArrowUp" => s.on.set(on.saturating_sub(1)),
        "Enter" | "Tab" if !k.shift && !k.ctrl && !k.alt && !k.meta => {
            let person = untracked(|| s.offers.get()[on].clone());
            choose(s, value, &person);
        }
        "Escape" => s.open.set(false),
        _ => return false,
    }
    true
}

/// `person` in place of what was typed, and the list closed.
fn choose(s: Suggesting, value: Signal<String>, person: &PersonEntry) {
    let line = untracked(|| value.get());
    value.set(pick(&line, person));
    s.open.set(false);
}

/// One person offered: their name over their address (an address alone
/// when there is no name), with what was typed in bold.
fn row(
    __scope: &mut RenderScope,
    s: Suggesting,
    value: Signal<String>,
    person: PersonEntry,
) -> NodeHandle {
    let address = person.address.clone();
    let lit = Memo::new(move || {
        let at = s.offers.get().iter().position(|p| p.address == address);
        at.is_some() && at == s.highlighted()
    });
    let (top, under) = match &person.name {
        Some(name) => (name.clone(), person.address.clone()),
        None => (person.address.clone(), String::new()),
    };
    let top = marked(__scope, value, top);
    let under = marked(__scope, value, under);
    // On the press, before the field loses the keyboard and the list goes.
    rsx! {
        div {
            class: {move || if lit.get() { "rcpt-opt on" } else { "rcpt-opt" }},
            role: "option",
            aria-selected: {move || if lit.get() { "true" } else { "false" }},
            onmousedown: move || choose(s, value, &person),
            span { class: "rcpt-name", {top} }
            span { class: "rcpt-address", {under} }
        }
    }
}

/// `text` with the first place the address being typed is in it (any
/// case) in bold, as it is typed.
fn marked(__scope: &mut RenderScope, value: Signal<String>, text: String) -> NodeHandle {
    let parts = Memo::new(move || split_at_match(&text, typing(&value.get())));
    rsx! {
        span {
            {move || parts.get().0}
            b { {move || parts.get().1} }
            {move || parts.get().2}
        }
    }
}

/// `text` around the first place `part` is in it, any case: before, the
/// match, after. All of it before when there is none, or when lowercasing
/// changes its length (positions in the lowercased text would not be
/// positions in `text`).
pub(crate) fn split_at_match(text: &str, part: &str) -> (String, String, String) {
    let part = part.to_lowercase();
    // Found on the text's own characters: lowercasing one can change its
    // length (İ, ẞ), so positions in the lowercased text are not the text's.
    let found = (!part.is_empty())
        .then(|| {
            text.char_indices().find_map(|(i, _)| {
                let rest = &text[i..];
                rest.char_indices()
                    .map(|(k, c)| i + k + c.len_utf8())
                    .find(|&end| text[i..end].to_lowercase() == part)
                    .map(|end| (i, end))
            })
        })
        .flatten();
    match found {
        Some((i, end)) => (text[..i].into(), text[i..end].into(), text[end..].into()),
        None => (text.into(), String::new(), String::new()),
    }
}

pub const CSS: &str = r#"
.compose-row.rcpt { position: relative; }
.rcpt-list {
    position: absolute; z-index: 6; left: 54px; top: 35px;
    width: min(440px, calc(100% - 54px)); max-height: 226px; overflow-y: auto;
    display: flex; flex-direction: column; padding: 4px;
    border: 1px solid var(--line); border-radius: 8px;
    background: var(--surface); box-shadow: 0 6px 22px rgba(0,0,0,.14);
}
.rcpt-opt {
    flex: none; height: 44px; padding: 0 10px; border-radius: 5px;
    display: flex; flex-direction: column; justify-content: center; cursor: default;
}
.rcpt-opt:hover { background: var(--row-hover); }
.rcpt-opt.on { background: var(--accent-tint); }
.rcpt-name, .rcpt-address { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
.rcpt-name { font-size: 14px; color: var(--ink); }
.rcpt-opt.on .rcpt-name { color: var(--accent-ink); }
.rcpt-address { font-size: 12.5px; color: var(--muted); }
.rcpt-opt b { font-weight: 600; }
"#;

#[cfg(test)]
#[path = "compose_recipients_tests.rs"]
mod tests;
