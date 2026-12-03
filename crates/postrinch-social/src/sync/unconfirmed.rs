//! Groups a sync keeps as the person's without reading whether they still
//! are (docs/ofscp.md, "When a group is the person's no longer"): the
//! group's provider refused to say, in a way that does not say they are
//! out. What is kept of the group stays, as [`super::gone`] says it must,
//! and the group is marked [`SocialGroup::unconfirmed`], so the window can
//! say so and offer to remove it from the list. A sync that reads the
//! group again keeps it afresh, which clears the mark.
//!
//! A group at home that home lists is never unconfirmed: home's list is
//! its own word that the person is in it (§5.7). A group elsewhere has
//! only a pointer at home, which the person's clients write, so it says
//! nothing the group's provider does not confirm.

use postrinch_store::{GroupFound, SocialGroup};

use super::Run;
use crate::SocialResult;

impl Run<'_> {
    /// The person's group `uri` could not be read for whether they are
    /// still in it: it is spared, and marked unconfirmed if it is kept as
    /// theirs.
    pub(super) async fn unconfirmed(&mut self, uri: &str) -> SocialResult<()> {
        self.spared.insert(uri.to_owned());
        let (account, uri) = (self.actor(), uri.to_owned());
        self.social
            .blocking(move |store| {
                let Some(kept) = store.social_group(&account, &uri)? else {
                    return Ok(());
                };
                if kept.found != GroupFound::Member || kept.unconfirmed {
                    return Ok(());
                }
                store.put_social_group(&SocialGroup {
                    unconfirmed: true,
                    ..kept
                })
            })
            .await
    }
}
