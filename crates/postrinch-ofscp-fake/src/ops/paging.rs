//! §7.2 paging over a list that is not a timeline (members, reactions,
//! conversations, notifications, invites, join requests). A list is
//! ordered by a key of its items that does not change while they stay, and
//! a cursor is an item's key, tagged with the list it belongs to. A page
//! goes on strictly beyond that key, so items that leave between pages,
//! the cursor's own included, make no other be skipped or repeated. The
//! one list whose keys change is conversations, by newest activity (§7.4):
//! one written in between pages moves to the newest end.

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as BASE64;
use jiff::Timestamp;
use ofscp_core::LocalId;
use ofscp_core::wire::{Page, Paged};

use crate::problem::{Outcome, Problem};
use crate::state::timeline::PageQuery;

/// Where an item goes in its list: unlike any other item's.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Key {
    /// What orders the list first: a time in nanoseconds, or a number.
    order: i128,
    id: String,
}

impl Key {
    /// Ordered by `time`, then `id`.
    pub(crate) fn time(time: Timestamp, id: impl Into<String>) -> Self {
        Self {
            order: time.as_nanosecond(),
            id: id.into(),
        }
    }

    /// In the order made: by the number the provider's `id` ends with.
    pub(crate) fn made(id: &LocalId) -> Self {
        let digits = id
            .as_str()
            .trim_start_matches(|c: char| !c.is_ascii_digit());
        Self {
            order: digits.parse().expect("an id made here ends in a number"),
            id: id.as_str().to_owned(),
        }
    }

    /// As a cursor, its id in base64url so that it needs no escaping in a query.
    fn cursor(&self, tag: &str) -> String {
        format!("{tag}.{}.{}", self.order, BASE64.encode(&self.id))
    }

    fn parse(cursor: &str, tag: &str) -> Option<Self> {
        let key = cursor.strip_prefix(tag)?.strip_prefix('.')?;
        let (order, id) = key.split_once('.')?;
        Some(Self {
            order: order.parse().ok()?,
            id: String::from_utf8(BASE64.decode(id).ok()?).ok()?,
        })
    }
}

/// One page of `items`, ordered by `key` ascending (oldest first):
/// `backward` (the default) walks from the end.
pub(crate) fn page<T>(
    items: impl IntoIterator<Item = T>,
    query: &PageQuery,
    tag: &str,
    key: impl Fn(&T) -> Key,
) -> Outcome<Paged<T>> {
    let at = match &query.cursor {
        None => None,
        Some(c) => Some(
            Key::parse(c, tag)
                .ok_or_else(|| Problem::bad_request("the cursor is not from this list"))?,
        ),
    };
    let mut beyond: Vec<(Key, T)> = items
        .into_iter()
        .map(|item| (key(&item), item))
        .filter(|(k, _)| {
            at.as_ref()
                .is_none_or(|at| if query.forward { k > at } else { k < at })
        })
        .collect();
    beyond.sort_by(|(a, _), (b, _)| if query.forward { a.cmp(b) } else { b.cmp(a) });
    let more = beyond.len() > query.limit;
    beyond.truncate(query.limit);
    let cursor = |entry: Option<&(Key, T)>| entry.map(|(k, _)| k.cursor(tag));
    let page = Page {
        next_cursor: more.then(|| cursor(beyond.last())).flatten(),
        prev_cursor: cursor(beyond.first()),
    };
    Ok(Paged {
        items: beyond.into_iter().map(|(_, item)| item).collect(),
        page,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn walked(items: &[i128], cursor: Option<String>, forward: bool) -> Paged<i128> {
        let query = PageQuery {
            cursor,
            forward,
            limit: 2,
        };
        // Ids that would need escaping, as members' actors do.
        page(items.iter().copied(), &query, "t.1", |n| Key {
            order: *n,
            id: format!("a&b.{n}@x"),
        })
        .unwrap_or_else(|_| panic!("a cursor of this list"))
    }

    #[test]
    fn a_list_that_shrinks_between_pages_repeats_and_skips_nothing() {
        let first = walked(&[1, 2, 3, 4, 5, 6], None, false);
        assert_eq!(first.items, [6, 5]);
        // Ones already given leave, the cursor's own among them, and one
        // still to come.
        let next = first.page.next_cursor;
        let second = walked(&[1, 2, 4], next, false);
        assert_eq!(second.items, [4, 2]);
        let third = walked(&[1], second.page.next_cursor, false);
        assert_eq!(third.items, [1]);
        assert_eq!(third.page.next_cursor, None);
        // And back, from the page before.
        let back = walked(&[1, 4, 5], second.page.prev_cursor, true);
        assert_eq!(back.items, [5]);

        let first = walked(&[1, 2, 3, 4, 5], None, true);
        assert_eq!(first.items, [1, 2]);
        let second = walked(&[3, 4, 5], first.page.next_cursor, true);
        assert_eq!(second.items, [3, 4]);
    }

    #[test]
    fn another_lists_cursor_is_refused() {
        for cursor in ["t.2.1.61", "t.1", "t.1.x.61", "t.1.1.!!", "nonsense"] {
            let query = PageQuery {
                cursor: Some(cursor.to_owned()),
                forward: false,
                limit: 2,
            };
            let key = |n: &i128| Key {
                order: *n,
                id: String::new(),
            };
            assert!(page([1], &query, "t.1", key).is_err(), "{cursor}");
        }
    }

    #[test]
    fn made_order_is_by_number() {
        let id = |s: &str| LocalId::new(s).unwrap();
        assert!(Key::made(&id("rct_9")) < Key::made(&id("rct_10")));
    }
}
