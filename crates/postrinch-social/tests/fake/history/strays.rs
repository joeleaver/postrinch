//! Private messages here with a gap between them and the rest: ones sent
//! before anything was read, and edits of ones never read.

use postrinch_ofscp::http::Client;
use postrinch_ofscp::ofscp_core::wire::MessageUpdate;
use postrinch_ofscp::ofscp_core::{DmId, LocalId, dm_id};
use postrinch_social::{LiveEvent, Social};
use postrinch_store::SocialPlace;
use serde_json::json;

use super::{in_time, until};
use crate::common::{Home, home, requests_to};
use crate::live::dms::{away, to};
use crate::live::{Told, is_new, live, options, user};
use crate::outbox::{chat, queue};

pub fn stored(h: &Home, place: &str) -> SocialPlace {
    let store = h.social.store();
    store.social_place(&h.account(), place).unwrap().unwrap()
}

pub async fn all_older(h: &Home, place: &str) {
    let account = h.account();
    let older = async || h.social.fetch_older(&account, place).await.unwrap();
    in_time(async { while older().await.more {} }).await;
}

pub async fn go_live(h: &Home, sessions: usize) -> (Social, Told) {
    let social = h.social.clone().with_live_options(options());
    let mut told = Told::new(&social);
    in_time(social.go_live(&h.account())).await.unwrap();
    told.caught_up(sessions).await;
    (social, told)
}

#[tokio::test]
async fn a_post_before_anything_was_read_does_not_hide_a_gap() {
    let h = home().await;
    let (erin, client) = user(&h, "erin").await;
    let dm = dm_id(&erin, &h.ada);
    // Added before there was anything, the account keeps none of it.
    h.add().await;
    for i in 0..100 {
        let message = to(&h.ada, &format!("e{i}"), "hers", None);
        client.send_dm(&dm, &message).await.unwrap();
    }
    let account = h.account();
    let place = h
        .social
        .start_conversation(&account, &erin.to_string())
        .await
        .unwrap();
    queue(&h, "c1", &place, &chat("mine", None));
    h.social.send_outbox(&account).await.unwrap();
    assert_eq!(h.messages(&place).len(), 1);
    // The app is not running.
    for i in 100..170 {
        let message = to(&h.ada, &format!("e{i}"), "hers", None);
        client.send_dm(&dm, &message).await.unwrap();
    }
    let (_social, _told) = go_live(&h, 1).await;
    all_older(&h, &place).await;
    assert_eq!(h.messages(&place).len(), 171);
    assert!(!h.social.has_older(&account, &place).await.unwrap());
}

#[tokio::test]
async fn nor_does_one_hide_a_gap_on_either_side_of_a_conversation() {
    let h = home().await;
    let away = away(&h).await;
    let theirs = |n: std::ops::Range<i32>| {
        let away = &away;
        let h = &h;
        async move {
            for i in n {
                let hers = to(&h.ada, &format!("e{i}"), "hers", None);
                away.erin_at_ada.send_dm(&away.dm, &hers).await.unwrap();
                let mine = to(&away.erin, &format!("a{i}"), "mine", None);
                away.phone_away.send_dm(&away.dm, &mine).await.unwrap();
            }
        }
    };
    h.add().await;
    theirs(0..100).await;
    let account = h.account();
    let place = h
        .social
        .start_conversation(&account, &away.erin.to_string())
        .await
        .unwrap();
    queue(&h, "c1", &place, &chat("mine", None));
    h.social.send_outbox(&account).await.unwrap();
    assert_eq!(h.messages(&place).len(), 1);
    theirs(100..170).await;
    let (_social, _told) = go_live(&h, 2).await;
    all_older(&h, &place).await;
    assert_eq!(h.messages(&place).len(), 341);
    assert!(!h.social.has_older(&account, &place).await.unwrap());
}

/// What [`long_conversation`] gives.
struct Talk {
    erin: Client,
    place: String,
    third: LocalId,
    social: Social,
    told: Told,
}

/// Ada live in a conversation of 200 messages, the newest 50 here, and the
/// id of one of those that are not.
async fn long_conversation(h: &Home) -> Talk {
    let (erin, client) = user(h, "erin").await;
    let dm = dm_id(&erin, &h.ada);
    let mut third = None;
    for i in 0..200 {
        // Those never read are of an earlier time.
        let offset = if i < 100 { -100 } else { 0 };
        h.provider.faults().set_clock_offset(offset);
        let message = to(&h.ada, &format!("e{i}"), "hers", None);
        let sent = client.send_dm(&dm, &message).await.unwrap().into_message();
        if i == 2 {
            third = Some(sent.id);
        }
    }
    let (social, told) = live(h, 1).await;
    let place = dm.to_string();
    assert_eq!(h.messages(&place).len(), 50);
    Talk {
        erin: client,
        place,
        third: third.unwrap(),
        social,
        told,
    }
}

fn better() -> MessageUpdate {
    let update = json!({ "content": { "text": "better", "mime": "text/plain" } });
    serde_json::from_value(update).unwrap()
}

#[tokio::test]
async fn an_edit_of_a_message_never_read_is_no_message_here() {
    let h = home().await;
    let Talk {
        erin: client,
        place,
        third,
        social: _social,
        mut told,
    } = long_conversation(&h).await;
    let account = h.account();
    let before = stored(&h, &place);
    let below = h.social.older_below(&account, &place).await.unwrap();
    let dm = DmId::parse(&place).unwrap();
    client.edit_dm(&dm, &third, &better()).await.unwrap();
    client.delete_dm(&dm, &third).await.unwrap();
    let last = to(&h.ada, "last", "last", None);
    let last = client.send_dm(&dm, &last).await.unwrap().into_message();
    let last = last.id.to_string();
    told.until("a later message", |e| is_new(e, &last)).await;
    let edited = |e: &LiveEvent| matches!(e, LiveEvent::Message { id, .. } if id == third.as_str());
    assert!(!told.seen.iter().any(edited));
    assert_eq!(h.messages(&place).len(), 51);
    assert_ne!(
        stored(&h, &place).cursors.side(false).resume(),
        before.cursors.side(false).resume()
    );
    assert_eq!(
        h.social.older_below(&account, &place).await.unwrap(),
        below,
        "as far as before"
    );
    all_older(&h, &place).await;
    let kept = h.messages(&place);
    assert_eq!(kept.len(), 201);
    assert!(
        kept.iter()
            .find(|m| m.id == third.as_str())
            .unwrap()
            .deleted
    );
}

#[tokio::test]
async fn an_edit_of_a_message_missing_above_the_oldest_is_kept() {
    let h = home().await;
    let Talk {
        erin: client,
        place,
        third: _,
        social: _social,
        mut told,
    } = long_conversation(&h).await;
    // Nothing scrolled back to would bring it.
    let newest = h.messages(&place).remove(0);
    let store = h.social.store();
    store
        .remove_social_message(&h.account(), &place, &newest.id)
        .unwrap();
    let dm = DmId::parse(&place).unwrap();
    let id = LocalId::new(&newest.id).unwrap();
    client.edit_dm(&dm, &id, &better()).await.unwrap();
    told.until("the edit", |e| is_new(e, &newest.id)).await;
    assert_eq!(h.messages(&place).len(), 50);
}

#[tokio::test]
async fn an_old_message_here_already_is_not_where_a_lost_cursor_is_found() {
    let h = home().await;
    let Talk {
        erin: client,
        place,
        third,
        social,
        told: _told,
    } = long_conversation(&h).await;
    social.go_offline(&h.account()).await.unwrap();
    // As an engine that kept the edit left it.
    let store = h.social.store();
    let account = h.account();
    let mut stray = h.messages(&place).remove(0);
    let dm = DmId::parse(&place).unwrap();
    let edited = client.edit_dm(&dm, &third, &better()).await.unwrap();
    stray.id = third.to_string();
    stray.created = edited.created_at.as_millisecond();
    stray.message = serde_json::to_value(&edited).unwrap();
    store.put_social_message(&stray, "better").unwrap();
    let below = h.social.older_below(&account, &place).await.unwrap();
    assert!(below > Some(stray.created), "{below:?}");
    let asked = requests_to(&h.provider, &format!("/api/dms/{place}/messages")).len();
    store
        .change_social_place(&account, &place, |p| {
            p.cursors.side_mut(false).set_older(Some("expired"));
        })
        .unwrap();
    all_older(&h, &place).await;
    assert_eq!(h.messages(&place).len(), 200);
    assert!(!h.social.has_older(&account, &place).await.unwrap());
    let asked = requests_to(&h.provider, &format!("/api/dms/{place}/messages")).len() - asked;
    assert!(asked <= 6, "walked back once: {asked}");
}

#[tokio::test]
async fn a_side_that_holds_nothing_is_remembered() {
    let h = home().await;
    let away = away(&h).await;
    h.add().await;
    let account = h.account();
    let place = h
        .social
        .start_conversation(&account, &away.erin.to_string())
        .await
        .unwrap();
    let hers = |i: i32| to(&h.ada, &format!("e{i}"), "hers", None);
    for i in 0..120 {
        away.erin_at_ada.send_dm(&away.dm, &hers(i)).await.unwrap();
    }
    let path = format!("/api/dms/{place}/messages");
    away.provider.faults().hide_reads_ending(Some(&path));
    let page = h.social.fetch_older(&account, &place).await.unwrap();
    assert!(page.more);
    let theirs = || requests_to(&away.provider, &path).len();
    assert!(theirs() <= 1);
    all_older(&h, &place).await;
    assert_eq!(theirs(), 1, "asked once");
    assert!(!h.social.has_older(&account, &place).await.unwrap());
    assert_eq!(h.social.older_below(&account, &place).await.unwrap(), None);
    away.provider.faults().hide_reads_ending(None);
    // What Ada sends there later is the first of it, and nothing missed
    // after that is lost.
    let (social, _told) = go_live(&h, 2).await;
    queue(&h, "c1", &place, &chat("mine", None));
    h.social.send_outbox(&account).await.unwrap();
    let mine = |i: i32| to(&away.erin, &format!("a{i}"), "mine", None);
    social.go_offline(&account).await.unwrap();
    for i in 0..120 {
        away.phone_away.send_dm(&away.dm, &mine(i)).await.unwrap();
    }
    away.provider.faults().set_replay_limit(Some(0));
    let (_social, _told) = go_live(&h, 2).await;
    all_older(&h, &place).await;
    assert_eq!(h.messages(&place).len(), 241);
    assert!(!h.social.has_older(&account, &place).await.unwrap());
}

#[tokio::test]
async fn a_conversation_begun_while_live_is_backfilled_to_its_beginning() {
    let h = home().await;
    let (erin, client) = user(&h, "erin").await;
    let (social, mut told) = live(&h, 1).await;
    let account = h.account();
    let dm = dm_id(&erin, &h.ada);
    let path = format!("/api/dms/{dm}/messages");
    // As a provider answers where nothing was written yet.
    h.provider.faults().hide_reads_ending(Some(&path));
    let place = social
        .start_conversation(&account, &erin.to_string())
        .await
        .unwrap();
    let asked = || requests_to(&h.provider, &path).len();
    let begun = || stored(&h, &place).cursors.side(false).is_known();
    until(&h, "its beginning known", begun).await;
    assert!(asked() > 0);
    assert!(!h.social.has_older(&account, &place).await.unwrap());
    h.provider.faults().hide_reads_ending(None);
    queue(&h, "c1", &place, &chat("mine", None));
    h.social.send_outbox(&account).await.unwrap();
    let first = to(&h.ada, "first", "hers", None);
    let first = client.send_dm(&dm, &first).await.unwrap().into_message();
    let first = first.id.to_string();
    told.until("hers", |e| is_new(e, &first)).await;
    social.go_offline(&account).await.unwrap();
    for i in 0..120 {
        let message = to(&h.ada, &format!("e{i}"), "hers", None);
        client.send_dm(&dm, &message).await.unwrap();
    }
    h.provider.faults().set_replay_limit(Some(0));
    let (_social, _told) = go_live(&h, 1).await;
    assert_eq!(h.messages(&place).len(), 122, "with no scrolling");
    let store = h.social.store();
    assert_eq!(store.social_unread_count(&account, &place).unwrap(), 121);
}

#[tokio::test]
async fn a_message_of_a_conversation_not_subscribed_moves_no_cursor() {
    let h = home().await;
    let talk = long_conversation(&h).await;
    let place = talk.place.as_str();
    talk.social.go_offline(&h.account()).await.unwrap();
    let dm = DmId::parse(place).unwrap();
    let send = async |id: String| {
        let message = to(&h.ada, &id, "hers", None);
        let sent = talk.erin.send_dm(&dm, &message).await.unwrap();
        sent.into_message().id.to_string()
    };
    for i in 0..120 {
        send(format!("missed{i}")).await;
    }
    let faults = h.provider.faults();
    faults.set_replay_limit(Some(0));
    let path = format!("/api/dms/{place}/messages");
    faults.hide_reads_ending(Some(&path));
    let before = stored(&h, place);
    let (social, mut told) = go_live(&h, 1).await;
    let last = send("last".into()).await;
    told.until("it all the same", |e| is_new(e, &last)).await;
    assert_eq!(stored(&h, place).cursors, before.cursors);
    faults.hide_reads_ending(None);
    social.go_offline(&h.account()).await.unwrap();
    let (_social, _told) = go_live(&h, 1).await;
    all_older(&h, place).await;
    assert_eq!(h.messages(place).len(), 321);
}

#[tokio::test]
async fn one_that_came_before_the_place_was_subscribed_hides_no_gap() {
    let h = home().await;
    let (erin, client) = user(&h, "erin").await;
    let dm = dm_id(&erin, &h.ada);
    let say = |i: usize| {
        let message = to(&h.ada, &format!("e{i}"), "hers", None);
        let (client, dm) = (&client, &dm);
        async move { client.send_dm(dm, &message).await.unwrap().into_message() }
    };
    say(0).await;
    let (social, mut told) = live(&h, 1).await;
    let place = dm.to_string();
    let live_one = say(1).await.id.to_string();
    told.until("one live", |e| is_new(e, &live_one)).await;
    social.go_offline(&h.account()).await.unwrap();
    for i in 2..12 {
        say(i).await;
    }

    // Connected, and not subscribed yet, the account is sent one more. The
    // connection is lost before what was missed is sent.
    h.provider.faults().withhold_replays(true);
    let held = h
        .provider
        .faults()
        .hold_answers_ending("/api/me/notifications");
    let (social, mut told) = {
        let social = h.social.clone().with_live_options(options());
        let told = Told::new(&social);
        social.go_live(&h.account()).await.unwrap();
        (social, told)
    };
    held.caught(1).await;
    let early = say(12).await.id.to_string();
    drop(held);
    told.caught_up(1).await;
    told.until("the early one", |e| is_new(e, &early)).await;
    let before = stored(&h, &place).cursors;
    social.go_offline(&h.account()).await.unwrap();

    h.provider.faults().withhold_replays(false);
    let (_social, _told) = go_live(&h, 1).await;
    until(&h, "the replay", || h.messages(&place).len() >= 13).await;
    assert_eq!(h.messages(&place).len(), 13);
    assert_ne!(
        stored(&h, &place).cursors.side(false).resume(),
        before.side(false).resume(),
        "replayed"
    );
}
