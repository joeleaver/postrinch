//! The social views the person made: selections of places and groups
//! across accounts, in the person's order.

use super::{KEY, RECORD, SocialView, social_account_key};
use crate::codec::{Fields, FieldsBuilder};
use crate::{Store, StoreError, StoreResult};

const VIEW: &str = "SocialView";

impl Store {
    /// Keep a view, replacing the one with its id.
    pub fn put_social_view(&self, view: &SocialView) -> StoreResult<()> {
        self.social_locked(|| self.write_social_view(view))
    }

    /// Keep the view `decide` makes of the views kept now, with no other
    /// change to a view between that read and the write: places and groups
    /// an account's removal or a group's leaving took out of a view meanwhile
    /// are not put back from what was read before. `decide` may read the
    /// store, but must not change a social object (the lock is held).
    pub fn decide_social_view<E: From<StoreError>>(
        &self,
        decide: impl FnOnce(&[SocialView]) -> Result<SocialView, E>,
    ) -> Result<SocialView, E> {
        let _held = self.social_lock.lock().unwrap_or_else(|e| e.into_inner());
        let view = decide(&self.social_views()?)?;
        self.write_social_view(&view)?;
        Ok(view)
    }

    fn write_social_view(&self, view: &SocialView) -> StoreResult<()> {
        let fields = FieldsBuilder::new()
            .u64("order", view.order)
            .json(RECORD, view);
        self.social_put(VIEW, KEY, &view.id, fields)?;
        Ok(())
    }

    /// The view with this id.
    pub fn social_view(&self, id: &str) -> StoreResult<Option<SocialView>> {
        self.social_record(VIEW, KEY, id)
    }

    /// Every view, in the person's order (by id where two share a place).
    pub fn social_views(&self) -> StoreResult<Vec<SocialView>> {
        let mut views = self
            .db
            .scan_type_projected(VIEW, &[RECORD])?
            .into_iter()
            .map(|o| Fields::new(VIEW, o).json(RECORD))
            .collect::<StoreResult<Vec<SocialView>>>()?;
        views.sort_by(|a, b| (a.order, &a.id).cmp(&(b.order, &b.id)));
        Ok(views)
    }

    /// Delete a view. Returns whether it was here.
    pub fn remove_social_view(&self, id: &str) -> StoreResult<bool> {
        self.social_locked(|| self.social_remove(VIEW, KEY, id))
    }

    /// Take `account`'s group `uri`, and its places `places` (by id), out
    /// of every view: the person left the group, or removed it from their
    /// list. Views left empty stay: the person made them.
    pub fn forget_social_group_in_views(
        &self,
        account: &str,
        uri: &str,
        places: &[String],
    ) -> StoreResult<()> {
        let account = social_account_key(account);
        let ours = |of: &str| social_account_key(of) == account;
        self.social_locked(|| {
            for mut view in self.social_views()? {
                let (before, groups) = (view.places.len(), view.groups.len());
                view.places
                    .retain(|p| !(ours(&p.account) && places.contains(&p.id)));
                view.groups.retain(|g| !(ours(&g.account) && g.uri == uri));
                if (before, groups) != (view.places.len(), view.groups.len()) {
                    self.write_social_view(&view)?;
                }
            }
            Ok(())
        })
    }

    /// Take an account's places and groups out of every view (the account
    /// is being removed). Views left empty stay: the person made them.
    pub(super) fn forget_social_account_in_views(&self, account: &str) -> StoreResult<()> {
        let account = social_account_key(account);
        self.social_locked(|| {
            for mut view in self.social_views()? {
                let (places, groups) = (view.places.len(), view.groups.len());
                view.places
                    .retain(|p| social_account_key(&p.account) != account);
                view.groups
                    .retain(|g| social_account_key(&g.account) != account);
                if (places, groups) != (view.places.len(), view.groups.len()) {
                    self.write_social_view(&view)?;
                }
            }
            Ok(())
        })
    }
}
