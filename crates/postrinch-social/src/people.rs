//! Other people's profiles (§6.2), kept in memory only: what a window names
//! them by. Each account sees a person as their provider shows them to it,
//! so what one account read is not another's.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use postrinch_ofscp::ofscp_core::Actor;
use postrinch_store::social_account_key;

use crate::live::LiveEvent;
use crate::{Social, SocialResult, parse_actor};

/// How long a profile is good for before it is read again.
const FRESH: Duration = Duration::from_secs(60 * 60);
/// How long after a read that failed another is tried.
const RETRY: Duration = Duration::from_secs(60);

/// A person, as their profile tells of them.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Person {
    /// Their display name; `None` where they give none.
    pub name: Option<String>,
    /// Their about line.
    pub bio: Option<String>,
}

/// What each account read of people.
#[derive(Default)]
pub(crate) struct People {
    /// By account key and user (lower-cased).
    kept: Mutex<HashMap<(String, String), Entry>>,
}

struct Entry {
    /// What was last read; `None` while nothing was.
    person: Option<Person>,
    /// Whether the last read failed, and may be tried again.
    failed: bool,
    due: Instant,
}

impl People {
    fn kept(&self) -> std::sync::MutexGuard<'_, HashMap<(String, String), Entry>> {
        self.kept.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Whether `user` is to be read now, as `account`: not read yet, read
    /// long ago, or failed a while ago. The answer is yes once; another
    /// asking meanwhile waits for this one.
    fn take(&self, account: &str, user: &str, now: Instant) -> bool {
        let mut kept = self.kept();
        match kept.get_mut(&(account.to_owned(), user.to_owned())) {
            Some(entry) if entry.due > now => false,
            Some(entry) => {
                entry.due = now + RETRY;
                true
            }
            None => {
                let entry = Entry {
                    person: None,
                    failed: false,
                    due: now + RETRY,
                };
                kept.insert((account.to_owned(), user.to_owned()), entry);
                true
            }
        }
    }

    /// Keep what a read came to; whether it changed what is known. A read
    /// of an account forgotten meanwhile is not kept.
    fn read(&self, account: &str, user: &str, person: Option<Person>, now: Instant) -> bool {
        let mut kept = self.kept();
        let Some(entry) = kept.get_mut(&(account.to_owned(), user.to_owned())) else {
            return false;
        };
        entry.failed = person.is_none();
        match person {
            Some(person) => {
                entry.due = now + FRESH;
                let changed = entry.person.as_ref() != Some(&person);
                entry.person = Some(person);
                changed
            }
            // What was read before still names them.
            None => {
                entry.due = now + RETRY;
                false
            }
        }
    }

    /// `account` connected to a provider: what failed may be tried at once.
    pub(crate) fn retry(&self, account: &str, now: Instant) {
        for ((of, _), entry) in self.kept().iter_mut() {
            if of == account && entry.failed {
                entry.due = now;
            }
        }
    }

    /// Forget what `account` read: it is removed.
    pub(crate) fn forget(&self, account: &str) {
        self.kept().retain(|(of, _), _| of != account);
    }
}

impl Social {
    /// What `user`'s profile said when `actor`'s account last read it;
    /// `None` until it has ([`Social::learn_person`]).
    pub fn person(&self, actor: &str, user: &str) -> Option<Person> {
        let (account, user) = keys(actor, user).ok()?;
        let kept = self.people.kept();
        kept.get(&(account, user.1))?.person.clone()
    }

    /// Read `user`'s profile for `actor`'s account, unless it was lately:
    /// a signed request to their home provider, which their privacy
    /// settings may refuse. [`LiveEvent::Person`] tells of what changed.
    pub async fn learn_person(&self, actor: &str, user: &str) -> SocialResult<()> {
        let (account, (user, key)) = keys(actor, user)?;
        if !self.people.take(&account, &key, Instant::now()) {
            return Ok(());
        }
        let read = self.read_person(&account, &user).await;
        let person = read.as_ref().ok().cloned();
        if self.people.read(&account, &key, person, Instant::now()) {
            self.live.tell(LiveEvent::Person {
                account,
                user: user.to_string(),
            });
        }
        read.map(drop)
    }

    async fn read_person(&self, account: &str, user: &Actor) -> SocialResult<Person> {
        let account = self.account(&parse_actor(account)?).await?;
        let identity = self.identity(&account).await?;
        let client = self.client(&identity, user.domain());
        let profile = client.profile(user).await;
        let profile = self.checked(&identity, &client, profile).await?;
        let said = |s: Option<String>| s.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty());
        Ok(Person {
            name: said(profile.display_name),
            bio: said(profile.bio),
        })
    }
}

/// An account's key, and a user with theirs.
fn keys(actor: &str, user: &str) -> SocialResult<(String, (Actor, String))> {
    let account = social_account_key(&parse_actor(actor)?.to_string());
    let user = parse_actor(user)?;
    let key = social_account_key(&user.to_string());
    Ok((account, (user, key)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ADA: &str = "ada@one.example";
    const BOB: &str = "bob@two.example";

    fn named(name: &str) -> Option<Person> {
        Some(Person {
            name: Some(name.into()),
            bio: None,
        })
    }

    #[test]
    fn a_person_is_read_once_and_again_when_it_is_old() {
        let (people, now) = (People::default(), Instant::now());
        assert!(people.take(ADA, BOB, now));
        // Another asking while it is on its way.
        assert!(!people.take(ADA, BOB, now));
        assert!(people.read(ADA, BOB, named("Bob"), now));
        assert!(!people.take(ADA, BOB, now + RETRY * 2));
        assert!(people.take(ADA, BOB, now + FRESH));
        assert!(
            !people.read(ADA, BOB, named("Bob"), now + FRESH),
            "nothing new"
        );
        // Another account reads for itself.
        assert!(people.take("ada@two.example", BOB, now));
    }

    #[test]
    fn a_read_that_failed_keeps_the_name_and_is_tried_when_connected() {
        let (people, now) = (People::default(), Instant::now());
        people.take(ADA, BOB, now);
        people.read(ADA, BOB, named("Bob"), now);
        let later = now + FRESH;
        people.take(ADA, BOB, later);
        assert!(!people.read(ADA, BOB, None, later));
        let key = (ADA.to_owned(), BOB.to_owned());
        assert_eq!(people.kept()[&key].person, named("Bob"));
        assert!(!people.take(ADA, BOB, later));
        people.retry(ADA, later);
        assert!(people.take(ADA, BOB, later));
    }

    #[test]
    fn a_read_ending_after_its_account_was_removed_is_not_kept() {
        let (people, now) = (People::default(), Instant::now());
        people.take(ADA, BOB, now);
        people.forget(ADA);
        assert!(!people.read(ADA, BOB, named("Bob"), now));
        assert!(people.kept().is_empty());
    }
}
