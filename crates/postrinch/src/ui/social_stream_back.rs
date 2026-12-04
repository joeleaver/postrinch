//! A quote followed in the stream (social_stream_jump.rs): the stream goes
//! to the message once it is loaded, and "↓ Back to 10:15" over the
//! composer returns to the reply.

use rinch::prelude::*;
use rinch::{Effect, untracked};

use crate::social_stream::Loaded;
use crate::state::State;
use crate::ui::social_scroll::Scrolled;
use crate::ui::social_stream::anchor;

/// Go to a followed quote's message once a load brings it, and offer Back
/// while the jump lasts.
#[component]
pub fn social_stream_back(
    state: State,
    loaded: Memo<Option<Loaded>>,
    scrolled: Scrolled,
) -> NodeHandle {
    let jump = state.social.stream.jump;
    let going = scrolled.clone();
    Effect::new(move || {
        jump.with(|_| ());
        let Some(l) = loaded.get() else { return };
        untracked(|| {
            if let Some(at) = state.quote_arrives(&l) {
                going.show(&anchor(&at));
            }
        });
    });
    let line = Memo::new(move || {
        jump.with(|j| {
            j.as_ref()
                .filter(|j| j.at.is_some())
                .map(|j| format!("\u{2193} Back to {}", j.from_time))
        })
    });
    rsx! {
        div { class: "sstream-back",
            style: {move || if line.get().is_some() { "" } else { "display: none" }},
            button { class: "sstream-back-pill",
                onclick: move || {
                    if let Some(from) = state.back_from_quote() {
                        scrolled.show(&anchor(&from));
                    }
                },
                {move || line.get().unwrap_or_default()}
            }
        }
    }
}

/// Whether the row with element id `id` is the quoted message the stream
/// went to.
pub fn marked(state: State, id: &str) -> bool {
    state.social.stream.jump.with(|j| {
        j.as_ref()
            .and_then(|j| j.at.as_ref())
            .is_some_and(|at| anchor(at) == id)
    })
}
