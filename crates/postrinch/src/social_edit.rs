//! The social view panel's draft (the "Edit a view" state of the Social
//! mockup): a view's name, its places and groups, the kinds it shows, its
//! filter, how it reads and its count, changed in the panel and kept as
//! they are changed (social_keep.rs). A plain value, so its rules are
//! tested without a window.

use std::sync::atomic::{AtomicU64, Ordering};

use postrinch_commands::{BuiltInView, SocialViewEntry};
use postrinch_store::{ContentKind, GroupRef, PlaceRef, SocialView};

use crate::edit_saves::{Removal, Saves};

/// The kinds the panel's Show offers, in its order.
pub const KINDS: [ContentKind; 3] = [ContentKind::Chat, ContentKind::Memo, ContentKind::Article];

/// The places and groups of a view that were gone when last looked.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Gone {
    pub places: Vec<PlaceRef>,
    pub groups: Vec<GroupRef>,
}

impl Gone {
    /// `view` without them.
    fn without(&self, view: &SocialView) -> SocialView {
        let mut view = view.clone();
        view.places
            .retain(|p| !self.places.iter().any(|o| same_place(o, p)));
        view.groups
            .retain(|g| !self.groups.iter().any(|o| same_group(o, g)));
        view
    }
}

/// A view being changed or made in the panel.
#[derive(Debug, Clone, PartialEq)]
pub struct SocialEdit {
    /// Which opening of the panel this is: the fields stay put while a new
    /// view becomes one that is made.
    pub turn: u64,
    /// The view as it was when the panel opened, for Undo changes (as
    /// first made, for a new one). Its places and groups that are gone
    /// stay in it: they may come back by the time Undo changes is pressed.
    pub before: SocialView,
    /// The places and groups of `before` that were gone when the draft was
    /// last kept: no change of the panel's when the draft lacks them.
    pub gone: Gone,
    /// The view as it was last read or kept (no id until it is made): what
    /// differs from it in the draft is the panel's to keep.
    pub kept: SocialView,
    /// The view as changed so far.
    pub draft: SocialView,
    /// What a built-in view shows; `None` for one of the person's own.
    pub built_in: Option<BuiltInView>,
    /// A built-in view as it first was, to put back.
    pub original: Option<SocialView>,
    /// Why the draft could not be kept, or the view removed.
    pub error: Option<String>,
    /// Changes made, and how many of them are kept.
    pub saves: Saves,
}

impl SocialEdit {
    /// The panel on a view in the sidebar.
    pub fn of(entry: &SocialViewEntry) -> Self {
        Self::on(entry.view.clone(), entry.built_in, entry.original.clone())
    }

    /// The panel on a view not made yet.
    pub fn new_view() -> Self {
        let view = SocialView {
            id: String::new(),
            order: 0,
            name: String::new(),
            places: Vec::new(),
            groups: Vec::new(),
            filters: Default::default(),
            read_as: Default::default(),
            replies: Default::default(),
            count: Default::default(),
        };
        Self::on(view, None, None)
    }

    fn on(view: SocialView, built_in: Option<BuiltInView>, original: Option<SocialView>) -> Self {
        static TURNS: AtomicU64 = AtomicU64::new(0);
        Self {
            turn: TURNS.fetch_add(1, Ordering::Relaxed),
            before: view.clone(),
            gone: Gone::default(),
            kept: view.clone(),
            draft: view,
            built_in,
            original,
            error: None,
            saves: Saves::default(),
        }
    }

    /// Whether this is a view not made yet.
    pub fn is_new(&self) -> bool {
        self.kept.id.is_empty()
    }

    /// Whether the view is the one with `id`.
    pub fn is_of(&self, id: &str) -> bool {
        !self.is_new() && self.kept.id == id
    }

    /// Whether the view differs from when the panel opened, which Undo
    /// changes puts right. A view not made yet has nothing to go back to.
    pub fn changed(&self) -> bool {
        !self.is_new() && !same_view(&self.draft, &self.gone.without(&self.before))
    }

    /// Whether the draft has no name, without which no view is kept.
    pub fn unnamed(&self) -> bool {
        self.draft.name.trim().is_empty()
    }

    /// Undo changes: the draft as the view was when the panel opened, with
    /// what is gone, which the draft drops when it is kept ([`drop_gone`]).
    ///
    /// [`drop_gone`]: Self::drop_gone
    pub fn undo(&mut self) {
        self.draft = self.before.clone();
    }

    /// Take in the view as it is stored now, changed meanwhile by others
    /// (an agent, say): what the panel did not change follows it, and what
    /// it changed stays as the panel has it. Places and groups others
    /// added, took out or put in another order do so whatever the panel
    /// does to the rest.
    pub fn adopt(&mut self, stored: &SocialView) {
        fn one<T: Clone + PartialEq>(before: &mut T, kept: &T, draft: &mut T, stored: &T) {
            if kept != stored {
                if draft == kept {
                    *draft = stored.clone();
                }
                *before = stored.clone();
            }
        }
        fn each<T: Clone>(list: &mut Vec<T>, kept: &[T], stored: &[T], same: fn(&T, &T) -> bool) {
            let has = |list: &[T], one: &T| list.iter().any(|o| same(o, one));
            let unchanged =
                kept.len() == stored.len() && kept.iter().zip(stored).all(|(a, b)| same(a, b));
            if unchanged {
                return;
            }
            // Theirs, in their order, without what the panel took out, then
            // what only the panel has.
            let theirs = stored.iter().filter(|o| has(list, o) || !has(kept, o));
            let ours = list.iter().filter(|o| !has(kept, o) && !has(stored, o));
            *list = theirs.chain(ours).cloned().collect();
        }
        let (before, kept, draft) = (&mut self.before, &self.kept, &mut self.draft);
        // The space a name is kept without is no change of the panel's.
        if draft.name.trim() == kept.name && kept.name != stored.name {
            draft.name = stored.name.clone();
        }
        one(&mut before.name, &kept.name, &mut draft.name, &stored.name);
        one(
            &mut before.filters.kinds,
            &kept.filters.kinds,
            &mut draft.filters.kinds,
            &stored.filters.kinds,
        );
        one(
            &mut before.filters.search,
            &kept.filters.search,
            &mut draft.filters.search,
            &stored.filters.search,
        );
        one(
            &mut before.read_as,
            &kept.read_as,
            &mut draft.read_as,
            &stored.read_as,
        );
        one(
            &mut before.replies,
            &kept.replies,
            &mut draft.replies,
            &stored.replies,
        );
        one(
            &mut before.count,
            &kept.count,
            &mut draft.count,
            &stored.count,
        );
        for view in [before, draft] {
            each(&mut view.places, &kept.places, &stored.places, same_place);
            each(&mut view.groups, &kept.groups, &stored.groups, same_group);
            view.order = stored.order;
        }
        self.kept = stored.clone();
    }

    /// Drop the places and groups that are gone (their account removed,
    /// say), which can't be put in a view, from the draft. Those the stored
    /// view has stay there: they may come back. `before` keeps them too, for
    /// Undo changes once they are back; which of its are gone is noted.
    pub fn drop_gone(&mut self, places: &[PlaceRef], groups: &[GroupRef]) {
        let kept = &self.kept;
        let place_here = |one: &PlaceRef| {
            let is = |o: &PlaceRef| same_place(o, one);
            places.iter().any(is) || kept.places.iter().any(is)
        };
        let group_here = |one: &GroupRef| {
            let is = |o: &GroupRef| same_group(o, one);
            groups.iter().any(is) || kept.groups.iter().any(is)
        };
        self.draft.places.retain(&place_here);
        self.draft.groups.retain(&group_here);
        let before = &self.before;
        self.gone = Gone {
            places: before
                .places
                .iter()
                .filter(|p| !place_here(p))
                .cloned()
                .collect(),
            groups: before
                .groups
                .iter()
                .filter(|g| !group_here(g))
                .cloned()
                .collect(),
        };
    }

    /// The draft is kept, as `kept`. The name stays as it is typed: the
    /// space at its end is the start of the next word.
    pub fn keep(&mut self, kept: SocialView) {
        let made = self.is_new();
        let name = std::mem::take(&mut self.draft.name);
        self.draft = SocialView {
            name,
            ..kept.clone()
        };
        if made {
            // Undo changes can't take a view back to nothing.
            self.before = kept.clone();
        }
        self.kept = kept;
        self.error = None;
        self.saves.all_saved();
    }

    /// The panel once its built-in view is put back as it first was: open
    /// on the original, nothing changed. `None` for a view of the
    /// person's own, whose panel closes once it is deleted.
    pub fn put_back(&self) -> Option<SocialEdit> {
        let original = self.original.clone()?;
        Some(Self {
            turn: self.turn,
            ..Self::on(original.clone(), self.built_in, Some(original))
        })
    }

    /// What the left button of the panel's foot does, if anything: delete
    /// one of the person's views, or put a built-in one back as it first
    /// was (nothing when it is as it first was, or not made yet).
    pub fn removal(&self) -> Option<Removal> {
        if self.is_new() {
            return None;
        }
        match &self.original {
            None => Some(Removal::Delete),
            Some(original) if *original != self.kept || !same_view(original, &self.draft) => {
                Some(Removal::PutBack)
            }
            Some(_) => None,
        }
    }

    /// Whether the view's filters narrow what it shows: not for Drafts or
    /// All channels, which list drafts and places.
    pub fn filters_apply(&self) -> bool {
        self.built_in.is_none_or(BuiltInView::shows_messages)
    }

    /// Whether Show has `kind` ticked: every kind is when none is named.
    pub fn shows(&self, kind: ContentKind) -> bool {
        let kinds = &self.draft.filters.kinds;
        kinds.is_empty() || kinds.contains(&kind)
    }

    /// Tick or untick `kind` in Show. The last kind ticked stays: a view
    /// shows something. All three ticked is saved as none named, so kinds
    /// added to the protocol later show too.
    pub fn toggle_kind(&mut self, kind: ContentKind) {
        let mut on: Vec<ContentKind> = KINDS.into_iter().filter(|&k| self.shows(k)).collect();
        if let Some(at) = on.iter().position(|&k| k == kind) {
            if on.len() == 1 {
                return;
            }
            on.remove(at);
        } else {
            on.push(kind);
        }
        let on: Vec<ContentKind> = KINDS.into_iter().filter(|k| on.contains(k)).collect();
        self.draft.filters.kinds = if on.len() == KINDS.len() {
            Vec::new()
        } else {
            on
        };
    }

    /// Add a place to the view, once.
    pub fn add_place(&mut self, place: PlaceRef) {
        if !self.has_place(&place) {
            self.draft.places.push(place);
        }
    }

    /// Add a group, all of its channels, to the view, once.
    pub fn add_group(&mut self, group: GroupRef) {
        if !self.has_group(&group) {
            self.draft.groups.push(group);
        }
    }

    pub fn remove_place(&mut self, place: &PlaceRef) {
        self.draft.places.retain(|p| !same_place(p, place));
    }

    pub fn remove_group(&mut self, group: &GroupRef) {
        self.draft.groups.retain(|g| !same_group(g, group));
    }

    pub fn has_place(&self, place: &PlaceRef) -> bool {
        self.draft.places.iter().any(|p| same_place(p, place))
    }

    pub fn has_group(&self, group: &GroupRef) -> bool {
        self.draft.groups.iter().any(|g| same_group(g, group))
    }
}

/// Whether two views are kept as the same: the space around a name isn't.
fn same_view(a: &SocialView, b: &SocialView) -> bool {
    let named = |view: &SocialView| SocialView {
        name: view.name.trim().to_owned(),
        ..view.clone()
    };
    named(a) == named(b)
}

/// Accounts are keyed lower-cased; a place is one whatever the spelling.
pub fn same_place(a: &PlaceRef, b: &PlaceRef) -> bool {
    a.id == b.id && a.account.eq_ignore_ascii_case(&b.account)
}

fn same_group(a: &GroupRef, b: &GroupRef) -> bool {
    a.uri == b.uri && a.account.eq_ignore_ascii_case(&b.account)
}

#[cfg(test)]
#[path = "social_edit_tests.rs"]
mod tests;
