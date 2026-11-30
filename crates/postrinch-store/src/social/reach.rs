//! How far what is here of a place reaches with no gap: its *run*
//! (docs/ofscp.md, "Scrolling back").
//!
//! What ids are here does not say it. A post of the person's own is kept
//! from its provider's answer, whatever was missed before it; a newest
//! page is kept above what was missed; an edit may be of a message never
//! read. So each provider's side of a place says where its run ends and
//! starts ([`Reach`]): events that follow on from it raise its top, pages
//! scrolled back to lower its bottom, and a newest page or a backfill that
//! meets it joins it. A message outside of it is a stray: shown as any is,
//! and passed over when a gap's end is looked for.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use super::PlaceCursors;

/// A message, as a place in its provider's timeline.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mark {
    /// When it was made, in the provider's whole seconds: it alone does
    /// not say which of two messages is the older.
    pub at: i64,
    /// The id it is kept under.
    pub id: String,
}

/// A side's run: the newest and the oldest of the messages that are here
/// with none missing between. Both `None` when the provider had none; the
/// first to come starts it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reach {
    pub top: Option<Mark>,
    pub bottom: Option<Mark>,
}

impl Reach {
    /// The run of a page's messages (newest first, as the provider has
    /// them), where it is all there is.
    fn of(page: &[Mark]) -> Self {
        Self {
            top: page.first().cloned(),
            bottom: page.last().cloned(),
        }
    }

    /// Whether a page (newest first) of a walk down from the newest has
    /// come to the run: to its top, or, if the provider no longer has
    /// that, to a message kept that is older.
    pub fn meets(&self, page: &[Mark], kept: impl Fn(&str) -> bool) -> bool {
        self.top.as_ref().is_some_and(|top| {
            page.iter()
                .any(|m| m.id == top.id || (m.at < top.at && kept(&m.id)))
        })
    }

    /// Whether a page (newest first), or pages read one after the other,
    /// and the run have a message in common, so that nothing is missing
    /// between the two: one of the run's ends, or a message kept that is
    /// inside of it.
    fn joins(&self, page: &[Mark], kept: impl Fn(&str) -> bool) -> bool {
        let (Some(top), Some(bottom)) = (&self.top, &self.bottom) else {
            return false;
        };
        page.iter().any(|m| {
            let inside = bottom.at < m.at && m.at < top.at;
            m.id == top.id || m.id == bottom.id || (inside && kept(&m.id))
        })
    }

    /// The run goes up to `mark`, where it is not that far up already.
    fn raise(&mut self, mark: &Mark) {
        if self.top.as_ref().is_none_or(|top| mark.at > top.at) {
            self.top = Some(mark.clone());
        }
    }

    /// The run goes up to the top of a page that meets it.
    fn raise_to(&mut self, page: &[Mark]) {
        let Some(first) = page.first() else { return };
        if self
            .top
            .as_ref()
            .is_some_and(|top| page.iter().any(|m| m.id == top.id))
        {
            self.top = Some(first.clone());
        } else {
            self.raise(first);
        }
    }
}

/// A side's newest page, as it was read; or several read one after the
/// other, from the newest down.
#[derive(Debug, Clone)]
pub struct NewestPage {
    /// Its messages, newest first, as the provider has them.
    pub marks: Vec<Mark>,
    /// The cursor of its newest, which events resume from.
    pub resume: Option<String>,
    /// Where the page after it starts; `None` when there is none.
    pub next: Option<String>,
}

impl NewestPage {
    /// Whether all of it is among the messages `here`.
    pub fn is_here(&self, here: &HashSet<String>) -> bool {
        self.marks.iter().all(|m| here.contains(&m.id))
    }
}

/// What a place's cursors say of one provider's side of it.
#[derive(Debug)]
pub struct PlaceSide<'a> {
    /// Where events resume from.
    pub resume: &'a mut Option<String>,
    /// Where the page below the run starts.
    pub older: &'a mut Option<String>,
    /// Whether nothing is below the run.
    pub complete: &'a mut bool,
    pub reach: &'a mut Option<Reach>,
}

impl PlaceCursors {
    /// The side of the place's host, or, where `sent`, of the provider
    /// holding what the person sent in a conversation.
    pub fn side(&mut self, sent: bool) -> PlaceSide<'_> {
        if sent {
            PlaceSide {
                resume: &mut self.sent,
                older: &mut self.older_sent,
                complete: &mut self.sent_complete,
                reach: &mut self.reach_sent,
            }
        } else {
            PlaceSide {
                resume: &mut self.live,
                older: &mut self.older,
                complete: &mut self.complete,
                reach: &mut self.reach,
            }
        }
    }

    /// The run of a side.
    pub fn reach_of(&self, sent: bool) -> Option<&Reach> {
        if sent { &self.reach_sent } else { &self.reach }.as_ref()
    }

    /// Where a side's events resume from.
    pub fn resume_of(&self, sent: bool) -> Option<&str> {
        if sent { &self.sent } else { &self.live }.as_deref()
    }

    /// Whether a message made at `created` is below a side's run, where
    /// scrolling back would come to it.
    pub fn is_below(&self, sent: bool, created: i64) -> bool {
        let complete = if sent {
            self.sent_complete
        } else {
            self.complete
        };
        !complete
            && self
                .reach_of(sent)
                .and_then(|r| r.bottom.as_ref())
                .is_some_and(|bottom| created < bottom.at)
    }

    /// Forget how far back the place's history was read. Where live events
    /// resume from stays.
    pub(crate) fn forget_history(&mut self) {
        for sent in [false, true] {
            let side = self.side(sent);
            *side.older = None;
            *side.complete = false;
            *side.reach = None;
        }
    }
}

impl PlaceSide<'_> {
    /// Whether the run is known, with messages in it. Where it is not,
    /// reading the side begins from its newest page.
    pub fn has_run(&self) -> bool {
        self.reach.as_ref().is_some_and(|r| r.top.is_some())
    }

    /// Begin reading the side from its newest page: the page is the run.
    /// Events go on resuming from where they did: what they bring again is
    /// here already.
    pub fn begin(&mut self, page: NewestPage) {
        *self.reach = Some(Reach::of(&page.marks));
        *self.complete = page.next.is_none();
        *self.older = page.next;
        if self.resume.is_none() {
            *self.resume = page.resume;
        }
    }

    /// The side's newest page is kept; `kept` says which messages were
    /// here before. Whether it is now part of the run: it began it, or
    /// joined it. Apart from the run (above a gap, or, read before the run
    /// was begun, below one) it changes nothing, so that events do not
    /// resume above the gap, and scrolling back does not start there.
    pub fn newest(&mut self, page: NewestPage, kept: impl Fn(&str) -> bool) -> bool {
        if !self.has_run() {
            self.begin(page);
            return true;
        }
        let joins = |run: &Reach| run.joins(&page.marks, kept);
        if !self.reach.as_ref().is_some_and(joins) {
            return false;
        }
        self.joined(&page);
        if self.resume.is_none() {
            *self.resume = page.resume;
        }
        true
    }

    /// Every page from the newest down to the run `from`, as `walk`, is
    /// kept. Whether it is now part of the run: not when that is another
    /// by now, with a gap between, as for a place left and joined again.
    pub fn filled(&mut self, walk: NewestPage, from: &Reach, kept: impl Fn(&str) -> bool) -> bool {
        // Where the provider no longer has any of the run, a walk to the
        // side's first message shares none with it.
        let reached = |run: &Reach| {
            (run.top.is_some() && run.top == from.top) || run.joins(&walk.marks, kept)
        };
        if !self.reach.as_ref().is_some_and(reached) {
            return false;
        }
        self.joined(&walk);
        if walk.resume.is_some() {
            *self.resume = walk.resume;
        }
        true
    }

    /// The page below the run is kept, from and down to `ends`. Below an
    /// empty run, it is the run.
    pub fn older(&mut self, ends: Option<(Mark, Mark)>, next: Option<String>) {
        if let Some((top, bottom)) = ends {
            let begins = self.reach.as_ref() == Some(&Reach::default());
            let run = self.reach.get_or_insert_default();
            if begins {
                run.top = Some(top);
            }
            run.bottom = Some(bottom);
        }
        *self.complete = next.is_none();
        *self.older = next;
    }

    /// A message that follows on from where events resume has come.
    /// `changed` is whether it may be an older one, edited or deleted, and
    /// `doubtful` whether an empty run is only what a `404` said
    /// ([`Self::nothing_there`]): messages may be below the first to come.
    pub fn arrived(&mut self, mark: &Mark, changed: bool, doubtful: bool) {
        let Some(run) = self.reach.as_mut() else {
            return;
        };
        match &run.top {
            Some(top) if mark.at == top.at && !changed => run.top = Some(mark.clone()),
            Some(_) => run.raise(mark),
            // An older one, where there may be any, is below the first.
            None if run.bottom.is_none() && (!changed || (*self.complete && !doubtful)) => {
                *run = Reach::of(std::slice::from_ref(mark));
                *self.complete &= !doubtful;
            }
            None => {}
        }
    }

    /// The provider knows nothing of it: nothing was written yet, or it is
    /// out of reach for now, which a `404` does not tell apart.
    pub fn nothing_there(&mut self) {
        *self.reach = Some(Reach::default());
        *self.complete = true;
        *self.older = None;
    }

    /// `page`, between which and the run nothing is missing, is part of
    /// it.
    fn joined(&mut self, page: &NewestPage) {
        if let Some(run) = self.reach.as_mut() {
            run.raise_to(&page.marks);
        }
        if page.next.is_none() {
            self.all_is_here(page.marks.last());
        }
    }

    fn all_is_here(&mut self, oldest: Option<&Mark>) {
        *self.complete = true;
        *self.older = None;
        if let (Some(run), Some(oldest)) = (self.reach.as_mut(), oldest) {
            run.bottom = Some(oldest.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mark(at: i64, id: &str) -> Mark {
        Mark { at, id: id.into() }
    }

    fn page(marks: &[(i64, &str)], next: Option<&str>) -> NewestPage {
        NewestPage {
            marks: marks.iter().map(|(at, id)| mark(*at, id)).collect(),
            resume: Some("resume".into()),
            next: next.map(str::to_owned),
        }
    }

    /// Begun from a page of `b` and `a`, with more below.
    fn begun() -> PlaceCursors {
        let mut c = PlaceCursors::default();
        c.side(true)
            .begin(page(&[(20, "b"), (10, "a")], Some("next")));
        c
    }

    #[test]
    fn a_walk_meets_the_run_and_no_stray() {
        let c = begun();
        let run = c.reach_of(true).unwrap();
        let kept = |id: &str| id != "gone";
        assert!(!run.meets(&[mark(30, "mine"), mark(20, "same second")], kept));
        assert!(run.meets(&[mark(20, "x"), mark(20, "b")], kept));
        // Its top is no longer there.
        assert!(!run.meets(&[mark(15, "gone")], kept));
        assert!(run.meets(&[mark(10, "a")], kept));
    }

    #[test]
    fn a_newest_page_joins_the_run_or_changes_nothing() {
        let mut c = begun();
        c.sent = None;
        let before = c.clone();
        c.side(true)
            .newest(page(&[(40, "d"), (30, "c")], Some("n2")), |id| id == "d");
        assert_eq!(c, before, "above a gap");
        c.side(true)
            .newest(page(&[(40, "d"), (20, "b")], Some("n2")), |_| true);
        let run = c.reach_of(true).unwrap();
        assert_eq!(run.top, Some(mark(40, "d")));
        assert_eq!(run.bottom, Some(mark(10, "a")));
        assert_eq!(c.older_sent.as_deref(), Some("next"));
        assert_eq!(c.sent.as_deref(), Some("resume"));
        // One read before that does not take the top down.
        let before = c.clone();
        c.side(true)
            .newest(page(&[(30, "c"), (20, "b")], Some("n2")), |_| true);
        assert_eq!(c, before);
        // Read before the run began, below a gap.
        assert!(!c.side(true).newest(page(&[(5, "y")], None), |_| true));
        assert!(!c.side(true).newest(page(&[], None), |_| true));
        assert_eq!(c, before);
        // Its top is gone.
        let above = page(&[(50, "e"), (25, "c0")], Some("n2"));
        assert!(!c.side(true).newest(above.clone(), |_| false));
        assert!(c.side(true).newest(above, |id| id == "c0"));
        assert_eq!(c.reach_of(true).unwrap().top, Some(mark(50, "e")));
        // The whole of it.
        c.side(true)
            .newest(page(&[(50, "e"), (5, "first")], None), |_| false);
        assert!(c.sent_complete && c.older_sent.is_none());
        assert_eq!(c.reach_of(true).unwrap().bottom, Some(mark(5, "first")));
    }

    #[test]
    fn events_raise_the_top_and_start_an_empty_run() {
        let mut c = begun();
        c.side(true).arrived(&mark(20, "c"), false, true);
        assert_eq!(c.reach_of(true).unwrap().top, Some(mark(20, "c")));
        c.side(true).arrived(&mark(20, "b"), true, true);
        c.side(true).arrived(&mark(10, "a"), false, true);
        assert_eq!(c.reach_of(true).unwrap().top, Some(mark(20, "c")));
        c.side(true).arrived(&mark(30, "d"), true, true);
        assert_eq!(c.reach_of(true).unwrap().top, Some(mark(30, "d")));

        let mut c = PlaceCursors::default();
        c.side(false).arrived(&mark(1, "a"), false, false);
        assert_eq!(c.reach, None, "nothing says what is before it");
        c.side(false).nothing_there();
        let mut doubtful = c.clone();
        c.side(false).arrived(&mark(1, "a"), true, false);
        assert!(c.side(false).has_run() && c.complete);
        doubtful.side(false).arrived(&mark(1, "a"), true, true);
        assert!(!doubtful.side(false).has_run(), "others may be above it");
        doubtful.side(false).arrived(&mark(2, "b"), false, true);
        assert!(doubtful.side(false).has_run() && !doubtful.complete);
        // A run with a bottom alone: what is above it is not known.
        let mut c = PlaceCursors::default();
        let ends = (mark(1, "a"), mark(1, "a"));
        c.side(false).older(Some(ends), None);
        c.side(false).arrived(&mark(2, "b"), false, false);
        assert!(!c.side(false).has_run());
    }

    #[test]
    fn an_older_page_takes_the_bottom_down() {
        let mut c = begun();
        let ends = (mark(9, "y"), mark(5, "z"));
        c.side(true).older(Some(ends), Some("more".into()));
        let run = c.reach_of(true).unwrap();
        assert_eq!(run.top, Some(mark(20, "b")));
        assert_eq!(run.bottom, Some(mark(5, "z")));
        assert_eq!(c.older_sent.as_deref(), Some("more"));
        assert!(!c.sent_complete);
    }

    #[test]
    fn a_backfill_to_the_first_message_leaves_nothing_below() {
        let mut c = begun();
        let from = c.reach_of(true).unwrap().clone();
        let walk = page(&[(50, "x"), (40, "w"), (20, "b")], Some("n3"));
        assert!(c.side(true).filled(walk, &from, |_| false));
        assert!(!c.sent_complete);
        assert_eq!(c.older_sent.as_deref(), Some("next"));
        // Nor is any of the run there any more.
        let from = c.reach_of(true).unwrap().clone();
        let first = mark(55, "first");
        let walk = page(&[(60, "y"), (55, "first")], None);
        assert!(c.side(true).filled(walk, &from, |_| false));
        assert!(c.sent_complete && c.older_sent.is_none());
        let run = c.reach_of(true).unwrap();
        assert_eq!(run.top, Some(mark(60, "y")));
        assert_eq!(run.bottom, Some(first));
    }

    #[test]
    fn a_backfill_is_of_the_run_it_walked_to_or_of_one_it_joins() {
        let from = begun().reach_of(true).unwrap().clone();
        let walk = page(&[(50, "x"), (40, "w"), (20, "b")], None);
        // Joined again meanwhile, and read from another page.
        let again = |marks: &[(i64, &str)]| {
            let mut c = PlaceCursors::default();
            c.side(true).begin(page(marks, Some("again")));
            c
        };
        let mut c = again(&[(90, "z"), (80, "y")]);
        let before = c.clone();
        assert!(!c.side(true).filled(walk.clone(), &from, |_| true));
        assert_eq!(c, before, "there is a gap between the two");
        let mut c = again(&[(90, "z"), (40, "w")]);
        assert!(c.side(true).filled(walk.clone(), &from, |_| false));
        assert!(c.sent_complete);
        let run = c.reach_of(true).unwrap();
        assert_eq!(run.top, Some(mark(90, "z")), "not taken down");
        assert_eq!(run.bottom, Some(mark(20, "b")));
        // Joined again, and nothing read; or known to be empty.
        let mut c = PlaceCursors::default();
        assert!(!c.side(true).filled(walk.clone(), &from, |_| true));
        c.side(true).nothing_there();
        assert!(!c.side(true).filled(walk, &from, |_| true));
    }

    #[test]
    fn an_empty_run_begins_with_the_page_below_it_or_with_what_comes() {
        let mut c = PlaceCursors::default();
        c.side(true).begin(page(&[], Some("c1")));
        c.side(true).older(None, Some("c2".into()));
        assert_eq!(c.older_sent.as_deref(), Some("c2"));
        // An old one, edited: what is between is not here.
        c.side(true).arrived(&mark(1, "old"), true, false);
        assert!(!c.side(true).has_run());
        let mut other = c.clone();
        other.side(true).arrived(&mark(30, "c"), false, false);
        assert_eq!(other.reach_of(true).unwrap().bottom, Some(mark(30, "c")));
        let ends = (mark(20, "b"), mark(10, "a"));
        c.side(true).older(Some(ends), Some("c3".into()));
        let run = c.reach_of(true).unwrap();
        assert_eq!(run.top, Some(mark(20, "b")));
        assert_eq!(run.bottom, Some(mark(10, "a")));
        assert!(!c.sent_complete);
    }

    #[test]
    fn only_below_an_incomplete_run_is_scrolling_back_to_come() {
        let mut c = begun();
        assert!(c.is_below(true, 9));
        assert!(!c.is_below(true, 10) && !c.is_below(false, 9));
        let ends = (mark(5, "z"), mark(5, "z"));
        c.side(true).older(Some(ends), None);
        assert!(!c.is_below(true, 4));
        c.forget_history();
        assert!(!c.side(true).has_run());
    }
}
