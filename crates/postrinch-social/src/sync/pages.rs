//! A place's newest page of messages, kept (docs/ofscp.md, "Storage":
//! a place keeps the newest page when first seen, everything live after
//! that, and older pages on scrolling).

use std::collections::HashSet;
use std::sync::Arc;

use postrinch_ofscp::http::PageRequest;
use postrinch_ofscp::ofscp_core::Authority;
use postrinch_ofscp::ofscp_core::wire::MessagesPage;
use postrinch_store::{NewestPage, PlaceCursors, Stamp};

use super::Run;
use super::message::{Held, Reader, held_by, in_order, keep, marks, of_holder, page_orders};
use super::places::{Marker, Source, Target};
use crate::SocialResult;
use crate::live::{apply, markers, twin_marks};
use crate::mine::Mine;

impl Run<'_> {
    /// Fetch and keep `target`'s newest page. Returns whether it was
    /// reached.
    pub(super) async fn page(&mut self, target: &Target) -> SocialResult<bool> {
        // As it was before anything was asked.
        let (account, place) = (self.actor(), target.place.clone());
        let asked = self
            .social
            .blocking(move |store| store.social_place(&account, &place))
            .await?
            .map(|place| place.cursors)
            .unwrap_or_default();
        let Some(Newest {
            mut held,
            page,
            sent: sent_page,
        }) = self.newest(target).await?
        else {
            return Ok(false);
        };
        in_order(&mut held);
        let (account, place) = (self.actor(), target.place.clone());
        let first_sight = target.marker == Marker::FirstSight;
        let (own, any_here) = self
            .social
            .blocking(move |store| {
                let own = store
                    .social_place(&account, &place)?
                    .and_then(|p| p.read_marker);
                // Only asked where it decides anything.
                let any_here = first_sight
                    && own.is_none()
                    && !store.social_place_message_ids(&account, &place)?.is_empty();
                Ok((own, any_here))
            })
            .await?;
        // Seen before: a page of it was reached (were it empty), or a
        // message of it is here. A place only kept, out of reach, is not.
        let seen = any_here || asked.side(false).is_known();
        // A place with no provider marker reads by its own: nothing of it
        // is read where it has none, unless it is seen for the first time
        // now and that counts (`Marker::FirstSight`, `Marker::Guess`), or it
        // has one since.
        let marker = match (&target.marker, own) {
            (Marker::Own | Marker::FirstSight | Marker::Guess, Some(own)) => {
                Marker::Provider(Some(own))
            }
            (Marker::Own, None) => Marker::Provider(None),
            (Marker::FirstSight, None) if seen => Marker::Provider(None),
            (marker, None) => marker.clone(),
            (marker @ Marker::Provider(_), Some(_)) => marker.clone(),
        };
        let unread = unread(&held, &target.host, &marker, self.mine().await?);
        let reader = Reader {
            account: self.identity.actor(),
            place: &target.place,
            host: &target.host,
        };
        let kept: Vec<_> = held
            .iter()
            .zip(&unread)
            .map(|(held, &unread)| keep(&reader, held, unread))
            .collect();
        let last_activity = held.last().map(|h| h.message.created_at.as_millisecond());
        // A marker names a message the place's host holds.
        let newest_here = held
            .iter()
            .rev()
            .find(|h| h.holder == target.host)
            .map(|h| h.message.id.to_string());
        let count = kept.len();
        let orders = page_orders(&held, &kept);
        let host = target.host.clone();
        let (account, place) = (self.actor(), target.place.clone());
        let history = Arc::clone(&self.social.history);
        let sent = self
            .social
            .blocking(move |store| {
                let keeping = history.keeping();
                // What was here before.
                let here: HashSet<String> = store
                    .social_place_message_ids(&account, &place)?
                    .into_iter()
                    .map(|(_, id)| id)
                    .collect();
                let mut sent = Vec::new();
                for k in &kept {
                    let put = apply::put_paged(store, k, &keeping)?;
                    sent.extend(apply::sent(&k.message, &put));
                }
                // Each provider's page puts its own in order.
                for (holder, order) in &orders {
                    store.order_social_ties(&account, &place, order, &of_holder(&host, holder))?;
                }
                if marker == Marker::Guess {
                    store.change_social_account(&account, |a| {
                        a.read_guessed.insert(place.clone());
                    })?;
                }
                store.change_social_place_by_messages(&account, &place, |p, now| {
                    p.last_activity = p.last_activity.max(last_activity);
                    match marker {
                        // Moved below, forward only.
                        Marker::Provider(_) | Marker::Own => {}
                        Marker::FirstSight | Marker::Guess => {
                            if newest_here.is_some() {
                                p.read_marker = newest_here;
                            }
                        }
                    }
                    let pages = [(false, Some(page)), (true, sent_page)];
                    newest_kept(&mut p.cursors, &asked, pages, now, &here);
                })?;
                // Home's marker, once the page is kept: what was kept
                // before, up to it, is read too (it may have moved on
                // another device since), and so is the channel's twins.
                let moved = match &marker {
                    Marker::Provider(Some(read)) => {
                        twin_marks::move_with_twins(store, &account, &place, read)?
                    }
                    _ => Vec::new(),
                };
                Ok((sent, moved))
            })
            .await?;
        let (sent, moved) = sent;
        for event in sent {
            self.social.live.tell(event);
        }
        markers::tell_moved(self.social, moved);
        self.synced.messages += count;
        Ok(true)
    }

    /// The person's accounts, read once per sync.
    async fn mine(&mut self) -> SocialResult<&Mine> {
        if self.mine.is_none() {
            let account = self.actor();
            let mine = self
                .social
                .blocking(move |store| Mine::of(store, &account))
                .await?;
            self.mine = Some(mine);
        }
        Ok(self.mine.get_or_insert_default())
    }

    /// The newest page of `target`, or `None` when it is out of reach.
    async fn newest(&mut self, target: &Target) -> SocialResult<Option<Newest>> {
        let request = PageRequest::newest();
        let me = self.identity.actor().clone();
        let reader = Reader {
            account: &me,
            place: &target.place,
            host: &target.host,
        };
        match &target.source {
            Source::Channel {
                client,
                group,
                channel,
            } => {
                let found = client.messages(group, channel, &request).await;
                let page = self.reachable(client, found).await?.got();
                Ok(page.map(|page| Newest::new(&reader, page)))
            }
            Source::Conversation { dm, other } => {
                let home = self.home.clone();
                let found = home.dm_messages(dm, &request).await;
                let Some(page) = self.reachable(&home, found).await?.got() else {
                    return Ok(None);
                };
                let mut newest = Newest::new(&reader, page);
                if let Some(other) = other {
                    let found = other.dm_messages(dm, &request).await;
                    if let Some(theirs) = self.reachable(other, found).await?.got() {
                        newest.add_theirs(&reader, other.provider().endpoint().authority(), theirs);
                    }
                }
                Ok(Some(newest))
            }
        }
    }
}

/// A place's newest messages.
struct Newest {
    held: Vec<Held>,
    /// The page as the place's host gave it. Its newest message's cursor is
    /// where live events resume from (§7.1: event cursors and page cursors
    /// share one space, and a page's `prevCursor` marks its first item,
    /// §7.2).
    page: NewestPage,
    /// In a conversation with someone on another provider, the page of the
    /// messages the person sent, if it was read: its cursors are that
    /// provider's, as is its `dmId` subscription (§7.4).
    sent: Option<NewestPage>,
}

impl Newest {
    /// The newest page `reader`'s host gave.
    fn new(reader: &Reader, page: MessagesPage) -> Self {
        Self {
            page: newest_page(reader, reader.host, &page),
            held: held_by(reader.host, page.items),
            sent: None,
        }
    }

    /// Add the other provider's newest page of a conversation (§7.4: it
    /// holds the messages the person sent). Each provider's older pages
    /// have their own cursor, as each holds its own half of the history.
    fn add_theirs(&mut self, reader: &Reader, holder: &Authority, theirs: MessagesPage) {
        self.sent = Some(newest_page(reader, holder, &theirs));
        self.held.extend(held_by(holder, theirs.items));
    }
}

/// `page`, the newest of `holder`'s, as the place's cursors take it.
pub(crate) fn newest_page(reader: &Reader, holder: &Authority, page: &MessagesPage) -> NewestPage {
    NewestPage {
        marks: marks(reader, holder, &page.items),
        resume: page.page.prev_cursor.clone(),
        next: page.page.next_cursor.clone(),
    }
}

/// Which of a page's messages (oldest first) are unread by `marker`, a
/// marker of `host`'s: those it holds after the newest one read, but for
/// those the person wrote (`mine`). A marker not on the page is older
/// than all of it, as markers only move forward and this is the newest
/// page. The messages of a conversation held elsewhere are the person's
/// own, sent from here.
pub(crate) fn unread(held: &[Held], host: &Authority, marker: &Marker, mine: &Mine) -> Vec<bool> {
    let here = |h: &Held| h.holder == *host && !mine.wrote(&h.message.author);
    match marker {
        Marker::FirstSight | Marker::Guess => vec![false; held.len()],
        Marker::Own | Marker::Provider(None) => held.iter().map(here).collect(),
        Marker::Provider(Some(read)) => {
            let at = held
                .iter()
                .position(|h| here(h) && h.message.id.as_str() == read);
            held.iter()
                .enumerate()
                .map(|(i, h)| here(h) && at.is_none_or(|at| i > at))
                .collect()
        }
    }
}

/// The newest `pages` of a place, of its sides, are kept, the place's
/// cursors having been `asked` before they were read: `here` was here
/// before, `now` is. Where a page meets what is here it joins it, and
/// events resume from its newest if nothing says from where. Each provider
/// holds its own half of a conversation's history (§7.4), so each has its
/// own place to go back from.
fn newest_kept(
    cursors: &mut PlaceCursors,
    asked: &PlaceCursors,
    pages: [(bool, Option<NewestPage>); 2],
    now: &HashSet<String>,
    here: &HashSet<String>,
) {
    for (sent, page) in pages {
        // Not a page that is gone again, with its place, which was kept
        // again since.
        let Some(page) = page.filter(|page| page.is_here(now)) else {
            continue;
        };
        let side = cursors.side_mut(sent);
        side.newest(asked.side(sent), page, Stamp::fresh(), |id| {
            here.contains(id)
        });
    }
}

#[cfg(test)]
mod tests {
    use postrinch_ofscp::ofscp_core::wire::Message;
    use serde_json::json;

    use super::*;

    fn host(name: &str) -> Authority {
        Authority::canonicalize(name).unwrap()
    }

    fn page(ids: &[(&str, &str)]) -> Vec<Held> {
        ids.iter()
            .map(|(holder, id)| {
                let message: Message = serde_json::from_value(json!({
                    "id": id, "author": "bob@a.example", "type": "message",
                    "content": { "text": "x", "mime": "text/plain" },
                    "attachments": [], "createdAt": "2026-01-01T12:00:00Z",
                }))
                .unwrap();
                Held {
                    holder: host(holder),
                    message,
                    reactions: Vec::new(),
                }
            })
            .collect()
    }

    /// The person reading, who wrote none of the pages' messages.
    const ME: &str = "ada@a.example";

    #[test]
    fn messages_after_the_marker_are_unread() {
        let a = host("a.example");
        let p = page(&[
            ("a.example", "m1"),
            ("a.example", "m2"),
            ("a.example", "m3"),
        ]);
        assert_eq!(
            unread(
                &p,
                &a,
                &Marker::Provider(Some("m2".into())),
                &Mine::only([ME])
            ),
            [false, false, true]
        );
        assert_eq!(
            unread(&p, &a, &Marker::Provider(None), &Mine::only([ME])),
            [true, true, true]
        );
        assert_eq!(
            unread(
                &p,
                &a,
                &Marker::Provider(Some("m0".into())),
                &Mine::only([ME])
            ),
            [true, true, true]
        );
        assert_eq!(
            unread(&p, &a, &Marker::FirstSight, &Mine::only([ME])),
            [false, false, false]
        );
        assert_eq!(
            unread(&p, &a, &Marker::Own, &Mine::only([ME])),
            [true, true, true]
        );
    }

    /// What the person wrote is never unread, whatever the marker says.
    #[test]
    fn the_persons_own_messages_are_read() {
        let a = host("a.example");
        let p = page(&[("a.example", "m1"), ("a.example", "m2")]);
        let bob = "bob@a.example";
        assert_eq!(
            unread(&p, &a, &Marker::Provider(None), &Mine::only([bob])),
            [false, false]
        );
        assert_eq!(
            unread(
                &p,
                &a,
                &Marker::Provider(Some("m0".into())),
                &Mine::only([bob])
            ),
            [false, false]
        );
        assert_eq!(
            unread(&p, &a, &Marker::Own, &Mine::only([bob])),
            [false, false]
        );
    }

    #[test]
    fn a_marker_names_only_messages_its_provider_holds() {
        let a = host("a.example");
        // The person's own m2, held at b, shares an id with the marker.
        let p = page(&[
            ("a.example", "m1"),
            ("b.example", "m2"),
            ("a.example", "m3"),
        ]);
        assert_eq!(
            unread(
                &p,
                &a,
                &Marker::Provider(Some("m2".into())),
                &Mine::only([ME])
            ),
            [true, false, true]
        );
        assert_eq!(
            unread(&p, &a, &Marker::Provider(None), &Mine::only([ME])),
            [true, false, true]
        );
    }

    /// A page whose messages went with their place, which was kept again
    /// before the page's cursors were: nothing is begun of it.
    #[test]
    fn a_page_gone_with_its_place_begins_no_run() {
        let page = || NewestPage {
            marks: vec![postrinch_store::Mark {
                at: 1,
                id: "m1".into(),
            }],
            resume: Some("resume".into()),
            next: Some("older".into()),
        };
        let asked = PlaceCursors::default();
        let none = HashSet::new();
        let mut cursors = PlaceCursors::default();
        newest_kept(
            &mut cursors,
            &asked,
            [(false, Some(page())), (true, None)],
            &none,
            &none,
        );
        assert!(cursors.side(false).run().is_none());
        assert_eq!(cursors, PlaceCursors::default());
        // Here, it begins the run.
        let now = HashSet::from(["m1".to_owned()]);
        newest_kept(
            &mut cursors,
            &asked,
            [(false, Some(page())), (true, None)],
            &now,
            &none,
        );
        assert!(cursors.side(false).run().is_some());
    }
}
