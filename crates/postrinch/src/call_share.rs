//! Sharing one's screen in the call one is in: Share opens the system's
//! own picker (the desktop portal's, on Linux), and what the person picks
//! is shared once the host says yes (§9.5, in `postrinch-calls`). While
//! the picker is open the person may press Stop sharing, end the call or
//! leave it: only the last ask counts, in the same call only, and a share
//! picked too late is let go at once, never shared. Closing the picker is
//! the person changing their mind, so nothing is said of it.

use postrinch_calls::{CameraState, DeviceProblem, Screen};

use crate::call_act::is_current;
use crate::call_join::{Session, changed, detached, session};
use crate::state::State;

/// Open the picker and share what is picked, in the call one is in. With
/// no call, nothing opens.
pub(crate) fn share(state: State) {
    let Some(asked_in) = session() else {
        return;
    };
    let (join, ask) = (asked_in.join, next_ask(&asked_in));
    drop(asked_in);
    let opening = (state.social.call.reach.get().screen)();
    detached(async move {
        match opening.await {
            Ok(screen) => match session() {
                Some(s) if s.join == join && s.screen_asks.get() == ask => {
                    share_in(state, &s, screen);
                }
                _ => drop(screen),
            },
            Err(DeviceProblem::Refused) => {
                tracing::info!("the screen picker was closed");
            }
            Err(problem) => {
                tracing::info!("the screen was not shared: {problem}");
                if is_current(join) {
                    let said = format!("Your screen can't be shared: {problem}");
                    state.social.call.refused.set(Some(said));
                }
            }
        }
    });
}

/// Stop sharing, and let go of a share still being picked.
pub(crate) fn stop(session: &Session) {
    next_ask(session);
    session.screen.borrow_mut().take();
    session.media.set_screen(None);
}

/// Share `screen` in `session`'s call, keeping it to show on the stage
/// while the media shares it.
fn share_in(state: State, session: &Session, screen: Screen) {
    session.media.set_screen(Some(screen.clone()));
    if session.media.view().me.screen != CameraState::Off {
        *session.screen.borrow_mut() = Some(screen);
    }
    changed(state, session);
}

/// Count a new ask of the share, so a picking asked before it is let go.
fn next_ask(session: &Session) -> u64 {
    let ask = session.screen_asks.get() + 1;
    session.screen_asks.set(ask);
    ask
}
