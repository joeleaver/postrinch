//! Waits that give up when the engine stops working, not after a set time.
//!
//! On a slow disk (Windows CI) everything the engine does takes longer: a
//! flat timeout long enough for that holds up the run on every hang, and
//! one short enough not to fails a slow engine that was getting there. So
//! a wait here watches for signs of work, and gives up only once none has
//! shown for [`QUIET`]:
//!
//! - **events told**, on the engine's live channel (a [`crate::live::Told`]);
//! - **store writes**, counted by [`Store::writes`]: what the engine
//!   fetched or worked out, kept. On a slow disk this is where its time
//!   goes, and a catch-up tells nothing until it is done;
//! - **requests a fake provider received**: the engine asking for pages,
//!   sending, retrying.
//!
//! A stuck engine shows none of these, and fails after [`QUIET`]. An engine
//! that goes round in circles (retrying for ever, reconnecting) shows
//! signs all along, so every wait also gives up after [`LONGEST`] in all.
//! Either way the panic says which limit was hit, where the wait was, and
//! what was seen.

use std::fmt;
use std::panic::Location;
use std::time::{Duration, Instant};

use postrinch_ofscp_fake::FakeProvider;
use postrinch_store::Store;

use crate::common::{Home, LONGEST};

/// How long a wait goes on with no sign of work before it gives up: far
/// longer than any one step of the engine takes, however slow the disk.
pub const QUIET: Duration = Duration::from_secs(15);

/// How often a polling wait looks again.
const POLL: Duration = Duration::from_millis(10);

/// Signs of work, as counts that only grow while the engine works.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Work {
    /// `None` where the engine's events are not read.
    pub told: Option<usize>,
    pub writes: u64,
    /// `None` where no provider is watched.
    pub requests: Option<usize>,
}

impl Work {
    /// What was done since `before`.
    fn since(self, before: Work) -> Work {
        Work {
            told: self.told.zip(before.told).map(|(n, m)| n - m),
            writes: self.writes - before.writes,
            requests: self.requests.zip(before.requests).map(|(n, m)| n - m),
        }
    }
}

impl fmt::Display for Work {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(told) = self.told {
            write!(f, "{told} events told, ")?;
        }
        write!(f, "{} store writes", self.writes)?;
        match self.requests {
            Some(requests) => write!(f, ", {requests} requests received"),
            None => Ok(()),
        }
    }
}

/// Where a wait reads its signs of work: a store, and the fake providers
/// the engine talks to.
pub struct Signs<'a> {
    store: &'a Store,
    providers: Vec<&'a FakeProvider>,
}

impl<'a> Signs<'a> {
    /// `h`'s store and home provider.
    pub fn of(h: &'a Home) -> Self {
        Self {
            store: h.social.store(),
            providers: vec![&h.provider],
        }
    }

    /// These, and `provider` too.
    pub fn and(mut self, provider: &'a FakeProvider) -> Self {
        self.providers.push(provider);
        self
    }

    /// The work done so far, as these show it.
    pub fn work(&self) -> Work {
        Work {
            told: None,
            writes: self.store.writes(),
            requests: Some(self.providers.iter().map(|p| p.request_count()).sum()),
        }
    }
}

/// How long a wait has gone on, and when it last saw work done.
pub struct Patience {
    what: String,
    at: &'static Location<'static>,
    began: Instant,
    moved: Instant,
    first: Work,
    last: Work,
}

impl Patience {
    /// A wait for `what`, at `at`, beginning now, with `work` done so far.
    pub fn new(what: &str, at: &'static Location<'static>, work: Work) -> Self {
        let now = Instant::now();
        Self {
            what: what.to_owned(),
            at,
            began: now,
            moved: now,
            first: work,
            last: work,
        }
    }

    /// Note the work done by now. Once patience runs out, why: which limit
    /// was hit, where, and what was done meanwhile, for the panic.
    pub fn note(&mut self, work: Work) -> Result<(), String> {
        if work != self.last {
            self.last = work;
            self.moved = Instant::now();
        }
        let waited = self.began.elapsed();
        let still = self.moved.elapsed();
        let why = if still >= QUIET {
            format!(
                "no sign of work for {QUIET:?} (none since {:.1?} into the wait; \
                 {waited:.1?} in all)",
                self.moved - self.began
            )
        } else if waited >= LONGEST {
            format!(
                "{LONGEST:?} in all, the longest any wait may take, though the engine \
                 kept working (its last sign {still:.1?} ago): going round in circles?"
            )
        } else {
            return Ok(());
        };
        Err(format!(
            "gave up waiting for {} at {}: {why}\n  done while waiting: {}",
            self.what,
            self.at,
            work.since(self.first)
        ))
    }
}

/// Wait until `holds`, as long as `signs` show the engine working (see the
/// module's docs). `seen` describes what was there instead, for the panic
/// (nothing, if it says nothing).
#[track_caller]
pub fn until_with<'a>(
    signs: Signs<'a>,
    what: &'a str,
    mut holds: impl FnMut() -> bool + 'a,
    seen: impl FnOnce() -> String + 'a,
) -> impl Future<Output = ()> + 'a {
    let at = Location::caller();
    async move {
        let mut patience = Patience::new(what, at, signs.work());
        while !holds() {
            if let Err(gave_up) = patience.note(signs.work()) {
                match seen() {
                    seen if seen.is_empty() => panic!("{gave_up}"),
                    seen => panic!("{gave_up}\n  seen: {seen}"),
                }
            }
            tokio::time::sleep(POLL).await;
        }
    }
}

/// Wait until `holds`, as long as `h`'s engine is at work.
#[track_caller]
pub fn until<'a>(
    h: &'a Home,
    what: &'a str,
    holds: impl FnMut() -> bool + 'a,
) -> impl Future<Output = ()> + 'a {
    until_with(Signs::of(h), what, holds, String::new)
}
