//! Scrolling a stream back past what the store holds (docs/ofscp.md
//! "Scrolling back"): which of its places' providers is asked for older
//! messages and when, below what time nothing is shown until then, what
//! the line at the stream's top says, and how many messages to show once a
//! page is in. A view that shows its places whole asks as it is scrolled
//! back; a filtered one asks a page at a time, when the person says to.
//! Where a place begins is for the engine to say, with each load: it
//! keeps that with the history, and forgets it with it. Pure, so
//! it is tested without a window (social_stream_older_tests.rs);
//! social_write.rs asks, and social_stream_reach.rs reads how far back each
//! place goes.

use postrinch_store::{PlaceRef, social_account_key};

use crate::social_stream::{Loaded, PAGE};

/// A place with messages at its provider that may not be here.
#[derive(Debug, Clone, PartialEq)]
pub struct Reach {
    pub place: PlaceRef,
    /// The time below which they may be missing: [`i64::MAX`] when nothing
    /// is kept of it, or of one of its providers.
    pub below: i64,
}

/// The place to ask next: the one that goes back the least far.
pub fn next(reaches: &[Reach]) -> Option<&PlaceRef> {
    reaches.iter().max_by_key(|r| r.below).map(|r| &r.place)
}

/// The time below which a list of several places shows nothing: below it,
/// one of them may have messages that are not here, and their absence
/// would look like silence. A place nothing is kept of sets none, or it
/// would hide everything.
pub fn floor(reaches: &[Reach]) -> Option<i64> {
    reaches
        .iter()
        .map(|r| r.below)
        .filter(|below| *below != i64::MAX)
        .max()
}

/// Where the asks for a stream's older messages are.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Older {
    /// Which showing of a view or tab this is, counted: an ask made for
    /// one before it changes nothing shown.
    showing: u64,
    /// How many asks were answered, so a stream loaded before the last
    /// answer is told from one loaded after it.
    answered: u64,
    /// The place being asked.
    asking: Option<PlaceRef>,
    /// The place whose ask failed, and may be tried again.
    failed: Option<PlaceRef>,
    /// Places whose ask failed for good: not asked again until a view or
    /// tab is opened.
    given_up: Vec<PlaceRef>,
    /// The last page held nothing the list shows, and more is there.
    again: bool,
}

/// What a load of the stream goes by.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Wants {
    pub at: Stamp,
    /// Places not to ask, which hide nothing either.
    pub skip: Vec<PlaceRef>,
}

/// Where the asks were when a stream was loaded.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Stamp {
    showing: u64,
    answered: u64,
}

impl Stamp {
    /// Which showing of a view or tab it was loaded for.
    pub fn showing(self) -> u64 {
        self.showing
    }
}

/// An ask on its way, to know its answer by.
#[derive(Debug, Clone, PartialEq)]
pub struct Asked {
    showing: u64,
    pub place: PlaceRef,
}

/// What an ask came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    /// A page, with how many messages the list shows among its new ones,
    /// and whether there is more.
    Page { shown: usize, more: bool },
    /// It failed, and may be worth trying again.
    Failed { retry: bool },
}

/// What the line at the stream's top says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Line {
    Getting,
    /// With "Try again", when that may help.
    Failed {
        retry: bool,
    },
}

impl Line {
    pub fn text(self) -> &'static str {
        match self {
            Line::Getting => "Getting older messages\u{2026}",
            Line::Failed { .. } => "Couldn't get older messages.",
        }
    }
}

impl Older {
    /// A view or tab is opened, the one shown again included.
    pub fn reset(&mut self) {
        *self = Self {
            showing: self.showing + 1,
            answered: self.answered,
            ..Self::default()
        };
    }

    pub fn wants(&self) -> Wants {
        Wants {
            at: self.stamp(),
            skip: self.given_up.clone(),
        }
    }

    /// Whether a stream loaded `at` is of the showing there is now.
    pub fn shows(&self, at: Stamp) -> bool {
        at.showing == self.showing
    }

    fn stamp(&self) -> Stamp {
        Stamp {
            showing: self.showing,
            answered: self.answered,
        }
    }

    /// An ask for `place` goes out; `None` when one is on its way.
    pub fn ask(&mut self, place: PlaceRef) -> Option<Asked> {
        if self.asking.is_some() {
            return None;
        }
        self.failed = None;
        self.asking = Some(place.clone());
        Some(Asked {
            showing: self.showing,
            place,
        })
    }

    /// The place to ask again after a failure.
    pub fn retry(&self) -> Option<PlaceRef> {
        self.failed.clone()
    }

    /// `asked` was answered. Whether it was for what is shown now.
    pub fn answered(&mut self, asked: &Asked, answer: Answer) -> bool {
        if asked.showing != self.showing {
            return false;
        }
        self.asking = None;
        self.answered += 1;
        match answer {
            Answer::Page { shown, more } => self.again = shown == 0 && more,
            Answer::Failed { retry: true } => self.failed = Some(asked.place.clone()),
            Answer::Failed { retry: false } => {
                self.again = false;
                self.given_up.push(asked.place.clone());
            }
        }
        true
    }

    pub fn line(&self) -> Option<Line> {
        if self.asking.is_some() {
            Some(Line::Getting)
        } else if self.failed.is_some() {
            Some(Line::Failed { retry: true })
        } else if !self.given_up.is_empty() {
            Some(Line::Failed { retry: false })
        } else {
            None
        }
    }

    /// What to do for a stream that shows `loaded`, up to `limit`
    /// messages, scrolled near its top or not. Nothing until what was last
    /// asked for, of the store or of a provider, is in.
    pub fn step(&self, loaded: &Loaded, limit: usize, near_top: bool) -> Step {
        if loaded.at != self.stamp() || loaded.limit != limit {
            return Step::Nothing;
        }
        if loaded.older {
            return match near_top {
                true => Step::ShowMore(limit.max(loaded.messages.len()) + PAGE),
                false => Step::Nothing,
            };
        }
        // A filtered view asks only when the person says to (`further`):
        // its few matches could take every place's whole history.
        if !loaded.whole
            || self.asking.is_some()
            || self.failed.is_some()
            || !(near_top || self.again)
        {
            return Step::Nothing;
        }
        match &loaded.ask {
            Some(place) => Step::Ask(place.clone()),
            None => Step::Nothing,
        }
    }
}

impl Older {
    /// The place "Look further back" asks, in a filtered view that shows
    /// all the store holds of it: `None` where nothing more may be had,
    /// where the view shows its places whole (it asks by itself), and
    /// while an ask is on its way or failed.
    pub fn further(&self, loaded: &Loaded) -> Option<PlaceRef> {
        let idle = self.asking.is_none() && self.failed.is_none();
        let current = loaded.at == self.stamp();
        (!loaded.whole && !loaded.older && idle && current)
            .then(|| loaded.ask.clone())
            .flatten()
    }
}

/// What a stream does next to go further back.
#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    Nothing,
    /// Show this many of what the store holds.
    ShowMore(usize),
    /// Ask this place's provider.
    Ask(PlaceRef),
}

/// How many messages to show once a page with `new` of them is in, when
/// `shown` were shown and up to `limit` wanted.
pub fn with_page(limit: usize, shown: usize, new: usize) -> usize {
    limit.max(shown + new.max(PAGE))
}

/// Whether `place` is among `places`.
pub fn holds(places: &[PlaceRef], place: &PlaceRef) -> bool {
    places.iter().any(|p| {
        p.id == place.id && social_account_key(&p.account) == social_account_key(&place.account)
    })
}

#[cfg(test)]
#[path = "social_stream_older_tests.rs"]
mod tests;
