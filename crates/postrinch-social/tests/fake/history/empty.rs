//! Places known to be empty: what they miss while away is not lost; and
//! pages with no messages, which are gone past.

use std::time::Duration;

use postrinch_ofscp::http::Client;
use postrinch_ofscp::ofscp_core::{DmId, LocalId};
use serde_json::json;

use super::Scroll;
use super::strays::{all_older, go_live, stored};
use crate::common::{Home, home};
use crate::live::dms::to;
use crate::live::{is_new, user};

#[tokio::test]
async fn an_empty_place_out_of_reach_waits_with_all_it_missed() {
    let s = Scroll::synced(0).await;
    let before = s.stored();
    assert!(
        before.cursors.side(false).is_complete() && before.cursors.side(false).resume().is_none()
    );
    s.post(70);
    let faults = s.h.provider.faults();
    faults.hide_reads_ending(Some("/messages"));
    let (social, mut told) = s.go_live().await;
    told.caught_up(1).await;
    s.post(1);
    // An event while it cannot be read, if it comes, starts no run.
    told.settle(Duration::from_millis(700)).await;
    faults.hide_reads_ending(None);
    social.go_offline(&s.h.account()).await.unwrap();
    let (_social, mut told) = s.go_live().await;
    told.caught_up(1).await;
    s.all_older().await;
    assert_eq!(s.kept(), s.there(0, 71));
    assert!(!s.has_older().await);
}

/// Ada's conversation with Erin at her provider, known to be empty, its
/// pages answering `404` from then on; and `n` messages written in it, whose
/// ids are given.
pub async fn unwritten(h: &Home, n: usize) -> (Client, String, Vec<String>) {
    let (erin, client) = user(h, "erin").await;
    h.add().await;
    let account = h.account();
    let place = h
        .social
        .start_conversation(&account, &erin.to_string())
        .await
        .unwrap();
    let page = h.social.fetch_older(&account, &place).await.unwrap();
    assert!(!page.more);
    let path = format!("/api/dms/{place}/messages");
    h.provider.faults().hide_reads_ending(Some(&path));
    let mut missed = Vec::new();
    for i in 0..n {
        missed.push(write(h, &client, &place, &format!("missed {i}")).await);
    }
    (client, place, missed)
}

/// Erin writes `text`; its id.
async fn write(h: &Home, erin: &Client, place: &str, text: &str) -> String {
    let dm = DmId::parse(place).unwrap();
    let sent = erin.send_dm(&dm, &to(&h.ada, text, text, None)).await;
    sent.unwrap().into_message().id.to_string()
}

#[tokio::test]
async fn an_empty_conversation_still_not_there_has_all_from_its_first_message_on() {
    let h = home().await;
    let (erin, place, _) = unwritten(&h, 0).await;
    let account = h.account();
    let (social, mut told) = go_live(&h, 1).await;
    h.provider.faults().hide_reads_ending(None);
    let first = write(&h, &erin, &place, "first").await;
    told.until("hers", |e| is_new(e, &first)).await;
    let cursors = stored(&h, &place).cursors;
    assert!(cursors.side(false).resume().is_some(), "it is subscribed");
    assert!(cursors.side(false).run().is_some());
    social.go_offline(&account).await.unwrap();
    for i in 0..120 {
        write(&h, &erin, &place, &format!("later {i}")).await;
    }
    h.provider.faults().set_replay_limit(Some(0));
    let (_social, _told) = go_live(&h, 1).await;
    assert_eq!(h.messages(&place).len(), 121, "with no scrolling");
    all_older(&h, &place).await;
    assert!(!h.social.has_older(&account, &place).await.unwrap());
}

#[tokio::test]
async fn a_conversation_not_there_for_a_while_loses_nothing_it_missed() {
    let h = home().await;
    let (erin, place, missed) = unwritten(&h, 70).await;
    let account = h.account();
    let (_social, mut told) = go_live(&h, 1).await;
    let dm = DmId::parse(&place).unwrap();
    // One of those missed, edited, is no beginning either.
    let third = LocalId::new(&missed[2]).unwrap();
    let better = json!({ "content": { "text": "better", "mime": "text/plain" } });
    let better = serde_json::from_value(better).unwrap();
    erin.edit_dm(&dm, &third, &better).await.unwrap();
    told.until("the edit", |e| is_new(e, third.as_str())).await;
    let last = write(&h, &erin, &place, "last").await;
    told.until("hers", |e| is_new(e, &last)).await;
    h.provider.faults().hide_reads_ending(None);
    assert!(h.social.has_older(&account, &place).await.unwrap());
    all_older(&h, &place).await;
    assert_eq!(h.messages(&place).len(), 71);
    assert!(!h.social.has_older(&account, &place).await.unwrap());
}

#[tokio::test]
async fn pages_with_no_messages_are_gone_past() {
    let s = Scroll::new(160).await;
    let faults = s.h.provider.faults();
    faults.leave_out_newest(110);
    s.h.add().await;
    s.sync().await;
    assert!(s.kept().is_empty());
    let asked = s.asked();
    let page = s.older().await.unwrap();
    assert_eq!((page.kept, page.more), (40, true));
    assert_eq!(s.asked(), asked + 2, "one of them empty");
    assert!(s.stored().cursors.side(false).run().is_some());
    s.all_older().await;
    assert_eq!(s.kept(), s.there(110, 50));
    assert!(!s.has_older().await);
    // A backfill reads back to it.
    faults.leave_out_newest(0);
    let (_social, mut told) = s.go_live().await;
    told.caught_up(1).await;
    assert_eq!(s.kept(), s.there(0, 160));
}

#[tokio::test]
async fn a_page_with_no_messages_below_an_empty_run_is_kept_once() {
    let s = Scroll::new(120).await;
    let faults = s.h.provider.faults();
    faults.leave_out_newest(120);
    s.h.add().await;
    s.sync().await;
    let asked = s.asked();
    let page = s.older().await.unwrap();
    assert_eq!((page.kept, page.more), (0, false));
    assert_eq!(s.asked(), asked + 2);
    assert!(!s.has_older().await);
}
