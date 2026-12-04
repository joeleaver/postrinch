//! Groups a sync keeps as the person's without reading whether they still
//! are (docs/ofscp.md, "When a group is the person's no longer"): the
//! group's provider refused to say, in a way that does not say they are
//! out. What is kept of the group stays, as [`super::gone`] says it must,
//! and the group is marked [`SocialGroup::unconfirmed`], so the window can
//! say so and offer to remove it from the list. A sync that reads the
//! group again keeps it afresh, which clears the mark.
//!
//! A provider refusing the account's signature (`401`, §4.5) says nothing
//! of the person's groups there either, and is often a clock or key
//! trouble that clears up: a group it refused is spared, not marked.
//!
//! A group at home that home lists is never unconfirmed: home's list is
//! its own word that the person is in it (§5.7). A group elsewhere has
//! only a pointer at home, which the person's clients write, so it says
//! nothing the group's provider does not confirm.

use postrinch_ofscp::ofscp_core::ObjectUri;
use postrinch_store::{GroupFound, SocialGroup};

use super::Run;
use crate::SocialResult;

impl Run<'_> {
    /// The person's group `uri` could not be read for whether they are
    /// still in it: it is spared, and marked unconfirmed if it is kept as
    /// theirs, unless its provider refused the account's signature
    /// anywhere in this sync: then nothing it refused says anything of the
    /// membership.
    pub(super) async fn unconfirmed(&mut self, uri: &str) -> SocialResult<()> {
        self.spared.insert(uri.to_owned());
        let unsigned =
            ObjectUri::parse(uri).is_ok_and(|group| self.unsigned.contains(group.authority()));
        if unsigned {
            return Ok(());
        }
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

    /// The person's group `uri` at home, which home lists: home's list is
    /// its own word that they are in it (§5.7), so a mark an earlier sync
    /// set (for a group home did not list then) goes, though the group
    /// itself could not be read.
    pub(super) async fn confirmed(&mut self, uri: &str) -> SocialResult<()> {
        let (account, uri) = (self.actor(), uri.to_owned());
        self.social
            .blocking(move |store| {
                let Some(kept) = store.social_group(&account, &uri)? else {
                    return Ok(());
                };
                if !kept.unconfirmed {
                    return Ok(());
                }
                store.put_social_group(&SocialGroup {
                    unconfirmed: false,
                    ..kept
                })
            })
            .await
    }
}
