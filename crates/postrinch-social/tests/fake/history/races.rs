//! Scrolling back while other things happen: other asks, live events, the
//! account or the place going.

use std::pin::Pin;
use std::task::{Context, Poll, Waker};

use postrinch_ofscp::http::Client;
use postrinch_ofscp::ofscp_core::LocalId;
use postrinch_ofscp::ofscp_core::wire::{MessageUpdate, ReactionPut};
use postrinch_social::{LiveEvent, OlderPage, Social, SocialError};
use serde_json::json;
use tokio::task::JoinHandle;

use super::{Scroll, in_time};
use crate::live::{Told, is_new, live};
use postrinch_store::Stamp;

/// An ask of `social`'s, running by itself.
fn asking(s: &Scroll, social: &Social) -> JoinHandle<Result<OlderPage, SocialError>> {
    let (social, account, place) = (social.clone(), s.h.account(), s.place.clone());
    tokio::spawn(async move { in_time(social.fetch_older(&account, &place)).await })
}

/// Poll `f` once: it is to wait.
fn begin<T>(f: Pin<&mut impl Future<Output = T>>) {
    let polled = f.poll(&mut Context::from_waker(Waker::noop()));
    assert!(matches!(polled, Poll::Pending), "it did not wait");
}

pub async fn edit(s: &Scroll, bob: &Client, id: &LocalId) {
    let update = json!({ "content": { "text": "better", "mime": "text/plain" } });
    let update: MessageUpdate = serde_json::from_value(update).unwrap();
    bob.edit_message(&s.group, &s.channel, id, &update)
        .await
        .expect("edited");
}

pub async fn like(s: &Scroll, bob: &Client, id: &LocalId) {
    let looks: ReactionPut = serde_json::from_value(json!({})).unwrap();
    bob.put_reaction(&s.group, &s.channel, id, "+1", &looks)
        .await
        .expect("liked");
}

#[tokio::test]
async fn asks_made_together_are_one() {
    let s = Scroll::synced(160).await;
    let asked = s.asked();
    let hold = s.h.provider.faults().hold_answers_ending("/messages");
    let first = asking(&s, &s.h.social);
    hold.caught(1).await;
    // As far as waiting for its turn.
    let mut second = Box::pin(s.older());
    begin(second.as_mut());
    drop(hold);
    let first = first.await.unwrap().unwrap();
    let second = second.await.unwrap();
    assert_eq!(first, second);
    assert_eq!(first.kept, 50);
    assert_eq!(s.asked(), asked + 1, "one page was asked for");
    assert_eq!(s.kept(), s.there(0, 100));
}

#[tokio::test]
async fn an_ask_given_up_changes_nothing_and_the_next_has_its_turn() {
    let s = Scroll::synced(160).await;
    let before = s.stored();
    let hold = s.h.provider.faults().hold_answers_ending("/messages");
    let first = asking(&s, &s.h.social);
    hold.caught(1).await;
    let mut second = Box::pin(s.older());
    begin(second.as_mut());
    first.abort();
    assert!(first.await.unwrap_err().is_cancelled());
    assert_eq!(s.stored(), before);
    drop(hold);
    assert_eq!(second.await.unwrap().kept, 50);
    assert_eq!(s.kept(), s.there(0, 100));
}

#[tokio::test]
async fn what_happens_while_a_page_is_on_its_way_is_not_lost() {
    let s = Scroll::new(60).await;
    let bob = s.bob_client().await;
    let (social, mut told) = live(&s.h, 1).await;
    let before = s.stored();
    let all = s.h.provider.messages(&s.group, &s.channel);
    let [edited, deleted, liked] = [&all[0].id, &all[1].id, &all[2].id];

    let hold = s.h.provider.faults().hold_answers_ending("/messages");
    let ask = asking(&s, &social);
    hold.caught(1).await;
    edit(&s, &bob, edited).await;
    bob.delete_message(&s.group, &s.channel, deleted)
        .await
        .expect("deleted");
    like(&s, &bob, liked).await;
    let new = s.h.provider.post_as(&s.bob, &s.group, &s.channel, "new");
    // Events are kept in turn: those before it were.
    let id = new.id.to_string();
    told.until("the new message", |e| is_new(e, &id)).await;
    let during = s.stored();
    assert_ne!(
        during.cursors.side(false).resume(),
        before.cursors.side(false).resume()
    );
    drop(hold);
    let page = ask.await.unwrap().unwrap();
    assert_eq!((page.kept, page.more), (10, false));

    let kept = s.h.messages(&s.place);
    let find = |id: &LocalId| kept.iter().find(|m| m.id == id.as_str()).expect("kept");
    assert_eq!(find(edited).message["content"]["text"], "better");
    assert!(find(deleted).deleted);
    assert_eq!(find(liked).reactions.len(), 1);
    assert_eq!(s.kept(), s.there(0, 61));
    // The newest is new; what was scrolled back to is not.
    s.assert_no_news(&during, 51);
    told.until("the page", |e| matches!(e, LiveEvent::Older { .. }))
        .await;
    for id in [edited, deleted] {
        assert_eq!(told.messages_told(id.as_str()), 0, "{:?}", told.seen);
    }
}

#[tokio::test]
async fn reactions_noted_before_a_message_was_here_do_not_undo_later_ones() {
    let s = Scroll::new(60).await;
    let bob = s.bob_client().await;
    let (social, mut told) = live(&s.h, 1).await;
    // Not here, and its place read from the newest page.
    let all = s.h.provider.messages(&s.group, &s.channel);
    let id = &all.last().unwrap().id;
    let (account, store) = (s.h.account(), s.h.social.store());
    store
        .change_social_place(&account, &s.place, |p| {
            p.cursors.side_mut(false).forgotten(Stamp::fresh())
        })
        .unwrap();
    let here = s.h.messages(&s.place);
    let here = here.iter().find(|m| m.id == id.as_str()).expect("kept");
    store
        .remove_social_message(&account, &s.place, id.as_str())
        .unwrap();

    let hold = s.h.provider.faults().hold_answers_ending("/messages");
    let ask = asking(&s, &social);
    hold.caught(1).await;
    like(&s, &bob, id).await;
    // Events are kept in turn: the one before this was noted.
    let new = s.h.provider.post_as(&s.bob, &s.group, &s.channel, "new");
    told.until("the new message", |e| is_new(e, new.id.as_str()))
        .await;
    // Another read of the place keeps it.
    store.put_social_message(here, "").unwrap();
    let looks: ReactionPut = serde_json::from_value(json!({})).unwrap();
    bob.put_reaction(&s.group, &s.channel, id, "heart", &looks)
        .await
        .expect("reacted");
    told.until(
        "both reactions",
        |e| matches!(e, LiveEvent::Reactions { id: of, .. } if of == id.as_str()),
    )
    .await;
    drop(hold);
    ask.await.unwrap().unwrap();
    let kept = s.h.messages(&s.place);
    let kept = kept.iter().find(|m| m.id == id.as_str()).expect("kept");
    assert_eq!(kept.reactions.len(), 2);
}

#[tokio::test]
async fn a_page_made_before_an_edit_that_is_kept_does_not_undo_it() {
    let s = Scroll::new(60).await;
    let bob = s.bob_client().await;
    let (social, mut told) = live(&s.h, 1).await;
    // The page will have messages that are here already.
    s.change_cursors(|c| {
        let side = c.side_mut(false);
        let resume = side.resume().map(str::to_owned);
        side.set_older(resume.as_deref());
    });
    let all = s.h.provider.messages(&s.group, &s.channel);
    let [edited, deleted, liked] = [&all[40].id, &all[41].id, &all[42].id];

    let hold = s.h.provider.faults().hold_answers_ending("/messages");
    let ask = asking(&s, &social);
    hold.caught(1).await;
    edit(&s, &bob, edited).await;
    bob.delete_message(&s.group, &s.channel, deleted)
        .await
        .expect("deleted");
    like(&s, &bob, liked).await;
    told.until("the reaction", |e| matches!(e, LiveEvent::Reactions { .. }))
        .await;
    drop(hold);
    ask.await.unwrap().unwrap();
    let kept = s.h.messages(&s.place);
    let find = |id: &LocalId| kept.iter().find(|m| m.id == id.as_str()).expect("kept");
    assert_eq!(find(edited).message["content"]["text"], "better");
    assert!(find(deleted).deleted);
    assert_eq!(find(liked).reactions.len(), 1);
}

#[tokio::test]
async fn a_newest_page_read_again_keeps_the_reactions_here() {
    let s = Scroll::new(60).await;
    let bob = s.bob_client().await;
    let (social, mut told) = live(&s.h, 1).await;
    let liked = &s.h.provider.messages(&s.group, &s.channel)[40].id;
    like(&s, &bob, liked).await;
    told.until("the reaction", |e| matches!(e, LiveEvent::Reactions { .. }))
        .await;
    social.sync(&s.h.account()).await.unwrap();
    let kept = s.h.messages(&s.place);
    let kept = kept.iter().find(|m| m.id == liked.as_str()).unwrap();
    assert_eq!(kept.reactions.len(), 1);
}

#[tokio::test]
async fn going_offline_leaves_an_ask_to_finish() {
    let s = Scroll::new(60).await;
    let (social, _told) = live(&s.h, 1).await;
    let hold = s.h.provider.faults().hold_answers_ending("/messages");
    let ask = asking(&s, &social);
    hold.caught(1).await;
    social.go_offline(&s.h.account()).await.unwrap();
    drop(hold);
    assert_eq!(ask.await.unwrap().unwrap().kept, 10);
    assert_eq!(s.kept(), s.there(0, 60));
}

#[tokio::test]
async fn a_page_for_an_account_removed_meanwhile_is_not_kept() {
    let s = Scroll::synced(60).await;
    let hold = s.h.provider.faults().hold_answers_ending("/messages");
    let ask = asking(&s, &s.h.social);
    hold.caught(1).await;
    s.h.social.remove(&s.h.account()).await.unwrap();
    drop(hold);
    let error = ask.await.unwrap().unwrap_err();
    assert!(matches!(error, SocialError::NoAccount(_)), "{error}");
    assert!(s.kept().is_empty());
}

#[tokio::test]
async fn a_page_for_a_place_left_meanwhile_is_not_kept() {
    let s = Scroll::synced(60).await;
    let mut told = Told::new(&s.h.social);
    let hold = s.h.provider.faults().hold_answers_ending("/messages");
    let ask = asking(&s, &s.h.social);
    hold.caught(1).await;
    s.h.social
        .store()
        .remove_social_place(&s.h.account(), &s.place)
        .unwrap();
    drop(hold);
    let error = ask.await.unwrap().unwrap_err();
    assert!(matches!(error, SocialError::NoPlace { .. }), "{error}");
    assert!(s.kept().is_empty());

    // Kept again, it is read as at first, and only that is told.
    s.sync().await;
    assert_eq!(s.older().await.unwrap().kept, 10);
    told.until("a page", |e| matches!(e, LiveEvent::Older { .. }))
        .await;
    let tells = |e: &&LiveEvent| matches!(e, LiveEvent::Older { .. });
    assert_eq!(told.seen.iter().filter(tells).count(), 1);
    assert_eq!(s.kept(), s.there(0, 60));
}

#[tokio::test]
async fn a_page_for_a_place_joined_again_meanwhile_is_not_kept() {
    let s = Scroll::synced(160).await;
    let hold = s.h.provider.faults().hold_answers_ending("/messages");
    let ask = asking(&s, &s.h.social);
    hold.caught(1).await;
    let mut again = s.stored();
    again.cursors = Default::default();
    let store = s.h.social.store();
    store.remove_social_place(&s.h.account(), &s.place).unwrap();
    store.put_social_place(&again).unwrap();
    drop(hold);
    // It goes on with the place as it now is, with nothing kept.
    assert_eq!(ask.await.unwrap().unwrap().kept, 50);
    assert_eq!(s.kept(), s.there(0, 50));
    s.all_older().await;
    assert_eq!(s.kept(), s.there(0, 160));
}

#[tokio::test]
async fn a_page_held_back_past_a_change_of_where_it_starts_is_looked_at_again() {
    let s = Scroll::synced(160).await;
    let hold = s.h.provider.faults().hold_answers_ending("/messages");
    let ask = asking(&s, &s.h.social);
    hold.caught(1).await;
    // As another process on this store would: a page, and its cursor.
    let other = s.h.social_with_keys(s.h.keys.clone());
    let theirs = asking(&s, &other);
    hold.caught(2).await;
    drop(hold);
    let (ours, theirs) = (ask.await.unwrap().unwrap(), theirs.await.unwrap().unwrap());
    assert_eq!((ours.kept, theirs.kept), (50, 50), "each its own page");
    assert_eq!(s.kept(), s.there(0, 150));
}
