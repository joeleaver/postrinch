//! Replies whose parents go round in a circle. A provider may send a
//! message that answers itself, or two that answer each other: no member
//! of such a circle answers none or one not here, so none would begin what
//! its place keeps of its threads, and none would be listed. The oldest
//! member of each circle begins it instead, so that every message kept is
//! under one that is listed. What the provider said each answers is kept
//! as it said it; only the order (social/timeline.rs) chooses, read again
//! from what is kept, so it chooses the same however the messages came and
//! after the store is opened again.

use std::collections::HashMap;

use super::timeline::At;

/// The oldest member of each circle of parents among a place's messages:
/// `parents` holds, by key, where each comes and the key of what it
/// answers. Each circle is named once, whichever of its members the walk
/// meets first.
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
        let mut path: Vec<&str> = Vec::new();
        let mut next = Some(start.as_str());
        // Up through what each answers, until one answers none here or one
        // the walk has been to.
        while let Some(key) = next {
            match seen.get(key) {
                Some(Seen::Done) => break,
                Some(Seen::OnPath) => {
                    // The path came round to `key`: from it on is a circle.
                    let from = path.iter().position(|k| *k == key).unwrap_or(0);
                    let oldest = path[from..].iter().map(|k| &parents[*k].0).min();
                    heads.extend(oldest.cloned());
                    break;
                }
                None => {}
            }
            seen.insert(key, Seen::OnPath);
            path.push(key);
            next = parents[key]
                .1
                .as_deref()
                .filter(|parent| parents.contains_key(*parent));
        }
        for key in path {
            seen.insert(key, Seen::Done);
        }
    }
    heads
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
}
