//! A call someone started, after the calls mockup's "Call started" and
//! "Call started, window behind" (`design/mockups/ofscp-calls.html`).
//! In a channel heard for everything (`postrinch_commands::CallStarted`),
//! someone else's new call shows as a card where the call card sits, at
//! the sidebar's foot (`ui::call_started`), with Join and Not now; with
//! the window behind or hidden, the same news comes as a desktop notice,
//! under Settings › Notifications as new messages are, quiet hours
//! included. A call in a channel doesn't ring: neither makes a sound.
//!
//! While the person is in a call, or getting ready for one, neither shows
//! (the mockup says nothing of it; the least intrusive): the channel's
//! tab still marks the call, and it stays joinable there. Each call shows
//! once, however often the provider tells of it, and its card and notice
//! go when it ends. A call one joins or gets ready for, here or on
//! another device, is no news after: its card and notice go, and do not
//! come back once one leaves.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use jiff::tz::TimeZone;
use postrinch_commands::CallStarted;
use postrinch_model::name_for_window;
use rinch::notification::Notification;
use rinch::prelude::*;
use rinch::{Effect, batch, untracked};

use crate::notices::{NoticePrefs, Shows};
use crate::notify::{quiet_now, show_kept, told};
use crate::state::State;

thread_local! {
    /// What closes each desktop notice shown of a call going, by call:
    /// each closes when its call ends, or is joined or put off.
    static SHOWN: RefCell<HashMap<String, Closer>> = RefCell::new(HashMap::new());
}

/// What takes a desktop notice shown down.
pub type Closer = Box<dyn Fn()>;

/// A desktop notice of a call started: what it says, and what a click
/// on it does.
pub struct Notice {
    pub title: String,
    pub body: String,
    pub join: Box<dyn Fn()>,
}

/// Show `notice` on the desktop; what closes it, if it showed.
pub fn show_notice(notice: Notice) -> Option<Closer> {
    let Notice { title, body, join } = notice;
    let shown = show_kept(Notification::new(title).body(body).on_click(join))?;
    Some(Box::new(move || shown.close()))
}

/// Whether `call` is news: no account of the person's is in it, and they
/// have not put it off (`off`).
fn news(call: &CallStarted, off: &HashSet<String>) -> bool {
    !call.with_me && !off.contains(&call.key())
}

/// The call whose card shows, if any: the newest started that the person
/// has not put off or joined, while they are in no call and getting
/// ready for none.
pub fn card(state: State) -> Option<CallStarted> {
    let ui = state.social.call;
    if !ui.free() {
        return None;
    }
    let off = ui.not_now.get();
    ui.started
        .with(|s| s.iter().find(|c| news(c, &off)).cloned())
}

/// Close the card of `call`; the call stays joinable from its channel.
pub fn not_now(state: State, call: &CallStarted) {
    let key = call.key();
    close_notice(&key);
    state.social.call.not_now.update(|n| {
        n.insert(key);
    });
}

/// Join `call` as its channel's own Join does: Social, on the view a
/// message there opens in, on the channel, getting ready. While another
/// call is on or getting ready, only the channel opens. A channel whose
/// host is known not to take calls opens without getting ready.
pub fn join(state: State, call: &CallStarted) {
    let ui = state.social.call;
    let free = ui.free();
    batch(|| {
        not_now(state, call);
        crate::call_away::open_on(state, &call.view, &call.place);
        if free && ui.takes_calls(&call.place) != Some(false) {
            ui.get_ready(call.place.clone());
        }
    });
}

/// Who started `call`, by name, as its channel's account knows them.
pub fn who(state: State, call: &CallStarted) -> String {
    state.person_name(&call.place.account, &call.started_by)
}

/// The card's line: "◖ standup · Rust Audio".
pub fn line(call: &CallStarted) -> String {
    let place = format!("\u{25d6} {}", name_for_window(&call.place_name));
    match &call.group_name {
        Some(group) => format!("{place} \u{b7} {}", name_for_window(group)),
        None => place,
    }
}

/// A desktop notice's title and body for `call`, started by `who`, as the
/// person's settings say what a notice shows: who, unless it shows
/// nothing; always where.
pub fn notice(call: &CallStarted, who: &str, shows: Shows) -> (String, String) {
    let place = format!("\u{25d6} {}", name_for_window(&call.place_name));
    let body = match &call.group_name {
        Some(group) => format!("{place} in {}", name_for_window(group)),
        None => place,
    };
    let title = match shows {
        Shows::Nothing => "A call started".to_owned(),
        Shows::Everything | Shows::WhoAndSubject => format!("{who} started a call"),
    };
    (title, body)
}

/// Whether a call started is told by a desktop notice: Social's notices
/// are on, it is not quiet hours, the window is behind or hidden (in
/// front, its card tells it), and the person is in no call and getting
/// ready for none.
pub fn tells(prefs: &NoticePrefs, quiet: bool, in_front: bool, free: bool) -> bool {
    prefs.social && !quiet && !in_front && free
}

/// Tell of calls started, and take their notices away as they end.
pub fn watch(state: State) {
    put_off_joined(state);
    Effect::new(move || {
        let calls = state.social.call.started.get();
        untracked(|| tell(state, &calls));
    });
}

/// Put off, as Not now does, the call of the channel one is in or getting
/// ready for, and any call one is in on another device: its notice
/// closes, and once left it is no news.
pub fn put_off_joined(state: State) {
    let ui = state.social.call;
    Effect::new(move || {
        let live = ui.live.with(|l| l.as_ref().map(|l| l.place.id.clone()));
        let at = live.or_else(|| ui.ready.with(|r| r.as_ref().map(|r| r.id.clone())));
        let off = untracked(|| ui.not_now.get());
        let keys: Vec<String> = ui.started.with(|s| {
            (s.iter())
                .filter(|c| c.with_me || at.as_ref() == Some(&c.place.id))
                .map(CallStarted::key)
                .filter(|k| !off.contains(k))
                .collect()
        });
        if keys.is_empty() {
            return;
        }
        for key in &keys {
            close_notice(key);
        }
        untracked(|| ui.not_now.update(|n| n.extend(keys)));
    });
}

fn tell(state: State, calls: &[CallStarted]) {
    let going: Vec<String> = calls.iter().map(CallStarted::key).collect();
    let ended: Vec<String> = SHOWN.with(|s| {
        (s.borrow().keys())
            .filter(|k| !going.contains(k))
            .cloned()
            .collect()
    });
    for key in ended {
        close_notice(&key);
    }
    // A call gone is put off no more: its key is not seen again.
    let not_now = state.social.call.not_now;
    if not_now.with(|n| n.iter().any(|k| !going.contains(k))) {
        not_now.update(|n| n.retain(|k| going.contains(k)));
    }
    let prefs = state.notices.prefs.get();
    let off = not_now.get();
    // What can't be told now counts as told, as with messages: it is not
    // told late.
    let fresh: Vec<&CallStarted> = (calls.iter())
        .filter(|c| news(c, &off))
        .filter(|c| !told(format!("c|{}", c.key())))
        .collect();
    if fresh.is_empty() {
        return;
    }
    let quiet = quiet_now(&prefs, &TimeZone::system());
    if !tells(&prefs, quiet, window_focused(), state.social.call.free()) {
        return;
    }
    for call in fresh {
        let (title, body) = notice(call, &who(state, call), prefs.shows);
        let clicked = call.clone();
        let shown = (state.social.call.reach.get().notice)(Notice {
            title,
            body,
            join: Box::new(move || {
                state.bring_forward();
                join(state, &clicked);
            }),
        });
        if let Some(closer) = shown {
            SHOWN.with(|s| s.borrow_mut().insert(call.key(), closer));
        }
    }
}

fn close_notice(key: &str) {
    if let Some(close) = SHOWN.with(|s| s.borrow_mut().remove(key)) {
        close();
    }
}

#[cfg(test)]
#[path = "call_started_tests.rs"]
mod tests;
