//! Above a post or message an agent proposed (social_proposals.rs): who
//! wrote it, that it goes only when the person presses Publish or Send,
//! and the agent's reason in its words. As mail's compose banner
//! (ui/compose.rs), whose classes it shares; nothing shows for the
//! person's own drafts.

use postrinch_store::SocialProposal;
use rinch::prelude::*;

use crate::state::State;

/// The banner for the draft `draft` names, while it is an agent's
/// proposal. `press` is the button that sends it.
pub fn social_proposal_banner(
    __scope: &mut RenderScope,
    state: State,
    draft: Signal<Option<String>>,
    press: &'static str,
) -> NodeHandle {
    let proposal = Memo::new(move || {
        let id = draft.get()?;
        state.social.proposals.with(|all| {
            all.iter()
                .find(|d| d.id == id)
                .and_then(|d| d.proposal.clone())
        })
    });
    rsx! {
        div { class: "spb",
            if let Some(p) = proposal.get() {
                {banner(__scope, &p, press)}
            }
        }
    }
}

fn banner(__scope: &mut RenderScope, p: &SocialProposal, press: &'static str) -> NodeHandle {
    let title = format!("{} proposed this", p.agent);
    let goes = format!("Change anything you like. It goes only when you press {press}.");
    let reason = p.reason.clone().filter(|r| !r.trim().is_empty());
    rsx! {
        div { class: "spb-inner",
            div { class: "compose-banner",
                span { class: "compose-banner-title", {title} }
                span { {goes} }
            }
            if let Some(reason) = reason.clone() {
                div { class: "compose-aside",
                    span { class: "compose-aside-title", "The agent\u{2019}s reason, in its words" }
                    span { class: "compose-reason", {reason} }
                }
            }
        }
    }
}

pub const CSS: &str = r#"
.spb { flex: none; }
.spb-inner { display: flex; flex-direction: column; gap: 8px; padding: 10px 16px 0; }
"#;

#[cfg(test)]
#[path = "social_proposal_banner_tests.rs"]
mod tests;
