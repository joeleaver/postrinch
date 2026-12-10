//! The call away from its place, after the calls mockup's "In another
//! channel" and "In Mail, with video" (`design/mockups/ofscp-calls.html`):
//! leaving the call's place, or Social, keeps the call, which then sits
//! as a card at the foot of the sidebar in every mode (`ui::call_card`).
//! What the card shows is worked out here in plain Rust, so a test can
//! check it without a window; a click on the card goes back to the call.

use postrinch_commands::{ALL_CHANNELS, MESSAGES};
use postrinch_store::PlaceRef;
use rinch::batch;

use crate::call_stage::{Other, Seen};
use crate::social_ui::is_place;
use crate::state::{State, View};
use crate::ui::social::call_screen_shown;

/// Whether the call is on and away from what is shown: in another mode,
/// or in Social with anything but its call screen in front.
pub fn away(state: State) -> bool {
    state.social.call.live.with(Option::is_some) && !call_screen_shown(state)
}

/// Go back to the call: Social, on the view the call was joined in, on
/// the call's place. A view since deleted gives way to All channels, or
/// Messages for a private conversation's call.
pub fn go_back(state: State) {
    let Some(live) = state.social.call.live.get() else {
        return;
    };
    let kept = (state.social.views).with(|v| v.iter().any(|e| e.view.id == live.from.view));
    let view = match (kept, live.direct) {
        (true, _) => live.from.view.as_str(),
        (false, true) => MESSAGES,
        (false, false) => ALL_CHANNELS,
    };
    open_on(state, view, &live.place);
}

/// Social, on `view`, on `place`'s tab, as going back to a call or to a
/// call started goes there.
pub fn open_on(state: State, view: &str, place: &PlaceRef) {
    // A panel can stand in front of the call screen in a narrow window,
    // so it closes first. Closing one can change the open view (a new
    // view being made is saved and opened), so what is open is read
    // after it.
    state.close_social_panel();
    // Already open on a view that lists it: only its tab is chosen, so
    // what the view shows stays as it was, but for the writer, whose post
    // is kept as its draft.
    let listed = state.social.open.get() == view
        && (state.social.open_places().iter()).any(|p| is_place(p, place));
    batch(|| {
        state.view.set(View::Social);
        if listed {
            state.social.writer.close();
        } else {
            state.open_social_view(view);
        }
        state.choose_social_tab(Some(place.clone()));
    });
}

/// Whose camera shows above the card: of those with it on but oneself,
/// who speaks now, else who spoke last, else the first. Nobody's on:
/// none.
pub fn on_card<'a>(seen: &'a Seen, last_spoke: Option<&str>) -> Option<&'a Other> {
    let filming = || seen.others.iter().filter(|o| o.camera);
    filming()
        .find(|o| o.speaking)
        .or_else(|| filming().find(|o| Some(o.session.as_str()) == last_spoke))
        .or_else(|| filming().next())
}

/// Who speaks now, by name, as the card says it: "Mira speaking", "Mira
/// and Tomás speaking", "Mira and 2 others speaking".
pub fn speaking(names: &[String]) -> Option<String> {
    match names {
        [] => None,
        [one] => Some(format!("{one} speaking")),
        [one, two] => Some(format!("{one} and {two} speaking")),
        [one, rest @ ..] => Some(format!("{one} and {} others speaking", rest.len())),
    }
}

/// The card's line under the call's place: its group, how long the call
/// has gone (or that it is being joined), and who speaks, each that is
/// known, apart by " · ".
pub fn line(group: Option<&str>, running: Option<&str>, speaking: Option<&str>) -> String {
    let running = running.unwrap_or("Joining\u{2026}");
    (group.into_iter())
        .chain([running])
        .chain(speaking)
        .collect::<Vec<_>>()
        .join(" \u{b7} ")
}

#[cfg(test)]
#[path = "call_away_tests.rs"]
mod tests;
