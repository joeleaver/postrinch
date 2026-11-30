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

/// A side's newest page, as it was read.
#[derive(Debug, Clone)]
pub struct NewestPage {
    /// Its messages, newest first, as the provider has them.
    pub marks: Vec<Mark>,
    /// The cursor of its newest, which events resume from.
    pub resume: Option<String>,
    /// Where the page after it starts; `None` when there is none.
    pub next: Option<String>,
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
    /// here before. Where it meets the run it joins it; above a gap it
    /// changes nothing, so that events do not resume above the gap, and
    /// scrolling back does not start there.
    pub fn newest(&mut self, page: NewestPage, kept: impl Fn(&str) -> bool) {
        if !self.has_run() {
            return self.begin(page);
        }
        let Some(run) = self.reach.as_mut() else {
            return;
        };
        if page.next.is_some() && !run.meets(&page.marks, kept) {
            return;
        }
        run.raise_to(&page.marks);
        if page.next.is_none() {
            self.all_is_here(page.marks.last());
        }
        if self.resume.is_none() {
            *self.resume = page.resume;
        }
    }

    /// Every page from `page`, the newest, down to the run is kept; or, if
    /// `oldest` is given, down to that one, the side's first. Whether it
    /// was still so, and is now part of the run.
    pub fn filled(&mut self, page: NewestPage, oldest: Option<Option<&Mark>>) -> bool {
        if !self.has_run() {
            return false;
        }
        if let Some(run) = self.reach.as_mut() {
            run.raise_to(&page.marks);
        }
        if let Some(oldest) = oldest {
            self.all_is_here(oldest);
        }
        if page.resume.is_some() {
            *self.resume = page.resume;
        }
        true
    }

    /// The page below the run is kept, down to `oldest`.
    pub fn older(&mut self, oldest: Option<Mark>, next: Option<String>) {
        if oldest.is_some() {
            self.reach.get_or_insert_default().bottom = oldest;
        }
        *self.complete = next.is_none();
        *self.older = next;
    }

    /// A message that follows on from where events resume has come.
    /// `changed` is whether it may be an older one, edited or deleted.
    pub fn arrived(&mut self, mark: &Mark, changed: bool) {
        let Some(run) = self.reach.as_mut() else {
            return;
        };
        match &run.top {
            Some(top) if mark.at == top.at && !changed => run.top = Some(mark.clone()),
            Some(_) => run.raise(mark),
            None if run.bottom.is_none() => *run = Reach::of(std::slice::from_ref(mark)),
            None => {}
        }
    }

    /// The provider holds nothing of it yet.
    pub fn nothing_there(&mut self) {
        *self.reach = Some(Reach::default());
        *self.complete = true;
        *self.older = None;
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
        // The whole of it.
        c.side(true)
            .newest(page(&[(40, "d"), (5, "first")], None), |_| false);
        assert!(c.sent_complete && c.older_sent.is_none());
        assert_eq!(c.reach_of(true).unwrap().bottom, Some(mark(5, "first")));
    }

    #[test]
    fn events_raise_the_top_and_start_an_empty_run() {
        let mut c = begun();
        c.side(true).arrived(&mark(20, "c"), false);
        assert_eq!(c.reach_of(true).unwrap().top, Some(mark(20, "c")));
        c.side(true).arrived(&mark(20, "b"), true);
        c.side(true).arrived(&mark(10, "a"), false);
        assert_eq!(c.reach_of(true).unwrap().top, Some(mark(20, "c")));
        c.side(true).arrived(&mark(30, "d"), true);
        assert_eq!(c.reach_of(true).unwrap().top, Some(mark(30, "d")));

        let mut c = PlaceCursors::default();
        c.side(false).arrived(&mark(1, "a"), false);
        assert_eq!(c.reach, None, "nothing says what is before it");
        c.side(false).nothing_there();
        c.side(false).arrived(&mark(1, "a"), false);
        assert!(c.side(false).has_run() && c.complete);
        // A run with a bottom alone: what is above it is not known.
        let mut c = PlaceCursors::default();
        c.side(false).older(Some(mark(1, "a")), None);
        c.side(false).arrived(&mark(2, "b"), false);
        assert!(!c.side(false).has_run());
    }

    #[test]
    fn an_older_page_takes_the_bottom_down() {
        let mut c = begun();
        c.side(true).older(Some(mark(5, "z")), Some("more".into()));
        let run = c.reach_of(true).unwrap();
        assert_eq!(run.top, Some(mark(20, "b")));
        assert_eq!(run.bottom, Some(mark(5, "z")));
        assert_eq!(c.older_sent.as_deref(), Some("more"));
        assert!(!c.sent_complete);
    }

    #[test]
    fn a_backfill_to_the_first_message_leaves_nothing_below() {
        let mut c = begun();
        let newest = page(&[(50, "x"), (40, "w")], Some("n2"));
        let first = mark(5, "first");
        assert!(c.side(true).filled(newest.clone(), None));
        assert!(!c.sent_complete);
        assert_eq!(c.older_sent.as_deref(), Some("next"));
        assert!(c.side(true).filled(newest, Some(Some(&first))));
        assert!(c.sent_complete && c.older_sent.is_none());
        let run = c.reach_of(true).unwrap();
        assert_eq!(run.top, Some(mark(50, "x")));
        assert_eq!(run.bottom, Some(first));
    }

    #[test]
    fn only_below_an_incomplete_run_is_scrolling_back_to_come() {
        let mut c = begun();
        assert!(c.is_below(true, 9));
        assert!(!c.is_below(true, 10) && !c.is_below(false, 9));
        c.side(true).older(Some(mark(5, "z")), None);
        assert!(!c.is_below(true, 4));
        c.forget_history();
        assert!(!c.side(true).has_run());
        assert!(!c.side(true).filled(page(&[(50, "x")], None), None));
    }
}
