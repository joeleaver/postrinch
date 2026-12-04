//! Replies whose parents go round in a circle. A provider may send a
//! message that answers itself, or two that answer each other: no member
//! of such a circle answers none or one not here, so none would begin what
//! its place keeps of its threads, and none would be listed. The oldest
//! member of each circle ([`circle_head`]) begins it instead, so that every
//! message kept is under one that is listed. What the provider said each
//! answers is kept as it said it; only the order (social/timeline.rs) and
//! the walk up a thread ([`Store::social_thread_root`]) choose, both read
//! from what is kept, so they choose the same however the messages came
//! and after the store is opened again.

use std::collections::HashMap;

use super::messages::{MESSAGE, message_key};
use super::timeline::At;
use super::timeline_reads::at_of;
use super::{KEY, SocialMessage};
use crate::{Store, StoreResult};

/// Which member of a circle begins its thread: of a walk up through what
/// each answers, `path`, that came back to the message keyed `back_to`, the
/// oldest from it on.
fn circle_head<'a>(path: &[&'a At], back_to: &str) -> &'a At {
    let from = path
        .iter()
        .position(|at| at.key == back_to)
        .expect("a walk comes back only to a message on its path");
    path[from..]
        .iter()
        .copied()
        .min()
        .expect("a circle has a member")
}

/// The member that begins each circle of parents among a place's
/// messages: `parents` holds, by key, where each comes and the key of what
/// it answers. Each circle is named once, whichever of its members the
/// walk meets first.
pub(super) fn circle_heads(parents: &HashMap<String, (At, Option<String>)>) -> Vec<At> {
    /// Where the walk has been: on the path walked now, or done.
    #[derive(Clone, Copy)]
    enum Seen {
        OnPath,
        Done,
    }
    let mut seen: HashMap<&str, Seen> = HashMap::with_capacity(parents.len());
    let mut heads = Vec::new();
    for start in parents.keys() {
        let mut path: Vec<&At> = Vec::new();
        let mut next = Some(start.as_str());
        // Up through what each answers, until one answers none here or one
        // the walk has been to.
        while let Some(key) = next {
            match seen.get(key) {
                Some(Seen::Done) => break,
                Some(Seen::OnPath) => {
                    heads.push(circle_head(&path, key).clone());
                    break;
                }
                None => {}
            }
            seen.insert(key, Seen::OnPath);
            let (at, parent) = &parents[key];
            path.push(at);
            next = parent
                .as_deref()
                .filter(|parent| parents.contains_key(*parent));
        }
        for at in path {
            seen.insert(&at.key, Seen::Done);
        }
    }
    heads
}

impl Store {
    /// The message that begins what a place keeps of the thread message
    /// `id` is in: up through what each answers, to one that answers none
    /// or one not here, or, where the answers go round in a circle, the
    /// member that begins it ([`circle_head`]): the message its place lists
    /// for that thread. `None` if `id` is not here, or that message's
    /// content is not here yet (a put was interrupted, and its repeat
    /// finishes it).
    pub fn social_thread_root(
        &self,
        account: &str,
        place: &str,
        id: &str,
    ) -> StoreResult<Option<SocialMessage>> {
        let mut path: Vec<At> = Vec::new();
        let mut rows = Vec::new();
        let mut next = Some(message_key(account, place, id));
        let mut back_to = None;
        while let Some(key) = next.take() {
            if path.iter().any(|at| at.key == key) {
                back_to = Some(key);
                break;
            }
            let Some(scalars) = self.find(MESSAGE, KEY, &key)? else {
                break;
            };
            next = scalars.opt_str("parent")?;
            path.push(at_of(&scalars)?);
            rows.push(scalars);
        }
        let root = match &back_to {
            Some(key) => {
                let walked: Vec<&At> = path.iter().collect();
                let head = circle_head(&walked, key);
                path.iter().position(|at| at == head)
            }
            None => path.len().checked_sub(1),
        };
        match root {
            Some(i) => self.decode_social_message(&rows[i]),
            None => Ok(None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(key: &str, created: i64) -> At {
        At {
            created,
            seq: 0,
            key: key.into(),
        }
    }

    fn place(messages: &[(&str, i64, Option<&str>)]) -> HashMap<String, (At, Option<String>)> {
        messages
            .iter()
            .map(|(key, created, parent)| {
                let parent = parent.map(str::to_owned);
                ((*key).to_owned(), (at(key, *created), parent))
            })
            .collect()
    }

    fn sorted(mut heads: Vec<At>) -> Vec<At> {
        heads.sort();
        heads
    }

    #[test]
    fn no_circle_has_no_heads() {
        let p = place(&[("a", 1, None), ("b", 2, Some("a")), ("c", 3, Some("gone"))]);
        assert!(circle_heads(&p).is_empty());
    }

    #[test]
    fn each_circle_is_headed_once_by_its_oldest() {
        let p = place(&[
            ("self", 5, Some("self")),
            ("b", 2, Some("a")),
            ("a", 3, Some("b")),
            // Answers into a circle without being in it.
            ("c", 1, Some("a")),
            ("x", 9, Some("z")),
            ("y", 7, Some("x")),
            ("z", 8, Some("y")),
        ]);
        let heads = sorted(circle_heads(&p));
        assert_eq!(heads, [at("b", 2), at("self", 5), at("y", 7)]);
    }

    #[test]
    fn a_circle_begins_after_where_the_walk_came_in() {
        // c answers into the circle a, b; c is older than both.
        let (c, a, b) = (at("c", 1), at("a", 3), at("b", 2));
        assert_eq!(circle_head(&[&c, &a, &b], "a"), &b);
    }
}
