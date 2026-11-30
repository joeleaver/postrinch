//! Clearing up after removals by versions of Postrinch that kept no record
//! of them and left much of an account behind.

use crate::gate::{Here, OWNED};
use crate::removal_record::SHED;
use crate::{Store, StoreResult};

/// Where clearing up after removals by versions that kept no record has
/// got to, which left much behind.
const LEFTOVERS: &str = "leftovers";
/// `version` of [`LEFTOVERS`]: the store is clear, the window's part is
/// left.
const LEFTOVERS_TO_TIDY: u32 = 1;
/// `version` of [`LEFTOVERS`]: nothing is left to clear.
const LEFTOVERS_CLEARED: u32 = 2;

impl Store {
    /// Delete what removals by earlier versions left in the store: what
    /// belongs to an account that is not here, people no mail refers to,
    /// views' accounts that are not here, and files nothing refers to. Once
    /// per store. Returns whether the window's own part is still to be
    /// done ([`Store::leftovers_tidied`]).
    pub fn clear_leftovers(&self) -> StoreResult<bool> {
        let _erase = self.erase_lock.lock().unwrap_or_else(|e| e.into_inner());
        match self.info(LEFTOVERS)? {
            Some(LEFTOVERS_TO_TIDY) => return Ok(true),
            Some(_) => return Ok(false),
            None => {}
        }
        self.erase_absent(|_| true)?;
        self.forget_in_views(|a| !self.is_here(a))?;
        self.remove_unused_people()?;
        self.collect_after_removal()?;
        // Even if nothing was there to delete: what earlier removals did
        // delete may still be in the files.
        self.put_info(SHED, 1)?;
        self.put_info(LEFTOVERS, LEFTOVERS_TO_TIDY)?;
        self.shed()?;
        Ok(true)
    }

    /// The window has cleared what earlier versions' removals left outside
    /// the store.
    pub fn leftovers_tidied(&self) -> StoreResult<()> {
        self.put_info(LEFTOVERS, LEFTOVERS_CLEARED)
    }

    /// A store just made: no earlier version has removed anything from it.
    pub(crate) fn has_no_leftovers(&self) -> StoreResult<()> {
        self.put_info(LEFTOVERS, LEFTOVERS_CLEARED)
    }

    /// Delete what an account that is not here yet, and is about to be
    /// added, would find left of it: none of that is the new one's. The
    /// caller has found no account with the key. What the window may still keep for
    /// it, such as an agent's leave to see it, is left for it to clear.
    pub(crate) fn clear_leftovers_of(&self, key: &str) -> StoreResult<()> {
        match self.info(LEFTOVERS)? {
            Some(LEFTOVERS_TO_TIDY) => return self.put_to_tidy(key),
            Some(_) => return Ok(()),
            None => self.put_to_tidy(key)?,
        }
        self.erase_absent(|owner| owner == key)?;
        self.forget_in_views(|a| a.key() == key && !self.is_here(a))
    }

    /// Delete what belongs to the accounts `wanted` takes that are not
    /// here. Asked again as each thing goes: an account added meanwhile
    /// loses nothing.
    fn erase_absent(&self, wanted: impl Fn(&str) -> bool) -> StoreResult<()> {
        let absent = |here: &Here, key: &str| !here.has(key) && !here.erasing(key);
        for (type_name, field) in OWNED {
            for (id, owner) in self.owned(type_name, field, &wanted)? {
                if absent(&self.here(), &owner) {
                    self.erase_object(type_name, id, |here| absent(here, &owner))?;
                    self.let_others_write();
                }
            }
        }
        self.forget_outbox_if(|owner| wanted(owner) && absent(&self.here(), owner))
    }
}
