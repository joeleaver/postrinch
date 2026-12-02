//! A place no run is kept of, whose backfill is wrongly answered that it
//! is out of reach, and what comes after that: it is no reason to take what
//! was missed for here.

use std::time::Duration;

use postrinch_ofscp::ofscp_core::wire::GroupPointerRequest;
use postrinch_ofscp::ofscp_core::{DmId, LocalId, ObjectUri};
use postrinch_ofscp_fake::FakeProvider;
use postrinch_social::LiveEvent;
use serde_json::json;

use super::Scroll;
use super::begun::{asking, syncing};
use super::empty::unwritten;
use super::strays::{all_older, go_live};
use crate::common::{PASSWORD, channel_uri, group_uri, home};
use crate::live::dms::{away, to};
use crate::live::{is_new, live};

#[tokio::test]
async fn an_edit_is_no_sign_that_an_empty_conversation_is_whole() {
    let h = home().await;
    let (erin, place, missed) = unwritten(&h, 5).await;
    let account = h.account();
    let (social, mut told) = go_live(&h, 1).await;
    let dm = DmId::parse(&place).unwrap();
    let third = LocalId::new(&missed[2]).unwrap();
    let better = json!({ "content": { "text": "better", "mime": "text/plain" } });
    let better = serde_json::from_value(better).unwrap();
    erin.edit_dm(&dm, &third, &better).await.unwrap();
    told.until("the edit", |e| is_new(e, third.as_str())).await;
    assert!(h.social.has_older(&account, &place).await.unwrap());
    h.provider.faults().hide_reads_ending(None);
    social.go_offline(&account).await.unwrap();
    let (_social, _told) = go_live(&h, 1).await;
    all_older(&h, &place).await;
    assert_eq!(h.messages(&place).len(), 5);
}

#[tokio::test]
async fn nor_is_a_message_the_other_provider_holds() {
    let h = home().await;
    let away = away(&h).await;
    h.add().await;
    let account = h.account();
    let place = h
        .social
        .start_conversation(&account, &away.erin.to_string())
        .await
        .unwrap();
    all_older(&h, &place).await;
    let faults = h.provider.faults();
    faults.hide_reads_ending(Some(&format!("/api/dms/{place}/messages")));
    for i in 0..5 {
        let hers = to(&h.ada, &format!("e{i}"), "hers", None);
        away.erin_at_ada.send_dm(&away.dm, &hers).await.unwrap();
    }
    let (social, mut told) = go_live(&h, 2).await;
    let mine = to(&away.erin, "a", "mine", None);
    let mine = away.phone_away.send_dm(&away.dm, &mine).await.unwrap();
    let mine = mine.into_message();
    h.provider.send_copy(&h.ada, &away.dm, &mine);
    told.settle(Duration::from_millis(500)).await;
    assert_eq!(h.messages(&place).len(), 1, "what Ada sent");
    faults.hide_reads_ending(None);
    social.go_offline(&account).await.unwrap();
    let (_social, _told) = go_live(&h, 2).await;
    all_older(&h, &place).await;
    assert_eq!(h.messages(&place).len(), 6);
}

#[tokio::test]
async fn a_page_scrolled_to_before_a_post_hides_none_missed() {
    // Nothing was read of the channel, and its backfill is told that it is
    // out of reach, while a page read before one more was posted is on its
    // way.
    let s = Scroll::new(5).await;
    let faults = s.h.provider.faults();
    faults.hide_reads_ending(Some("/messages"));
    s.h.add().await;
    s.sync().await;
    faults.hide_reads_ending(None);
    assert!(s.kept().is_empty());
    let held = faults.hold_answers_ending("/messages");
    let ask = asking(&s);
    held.caught(1).await;
    s.post(1);
    // Nothing more is held.
    let _none = faults.hold_answers_ending("/no such path");
    faults.hide_reads_ending(Some("/messages"));
    let (social, mut told) = s.go_live().await;
    told.caught_up(1).await;
    drop(held);
    // As its page does not count, it may have asked again, in vain.
    let _ = ask.await.unwrap();
    faults.hide_reads_ending(None);
    s.post(1);
    told.settle(Duration::from_millis(300)).await;
    social.go_offline(&s.h.account()).await.unwrap();
    let (_social, mut told) = s.go_live().await;
    told.caught_up(1).await;
    s.all_older().await;
    assert_eq!(s.kept(), s.there(0, 7));
}

#[tokio::test]
async fn nor_does_one_a_sync_read() {
    // At another provider, whose session connects while the sync runs.
    let h = home().await;
    let away = FakeProvider::start().await.unwrap();
    let dan = away.add_user("dan", PASSWORD);
    let group = away.create_group(&dan, "Away");
    let channel = away.create_channel(&group, "general");
    away.add_member(&group, &h.ada, "member");
    let uri = ObjectUri::canonicalize(&group_uri(&away, &group)).unwrap();
    let pointer = GroupPointerRequest { role: None };
    h.phone.put_group_pointer(&uri, &pointer).await.unwrap();
    let post = |n: usize| {
        for i in 0..n {
            away.post_as(&dan, &group, &channel, &format!("message {i}"));
        }
    };
    post(5);
    let faults = away.faults();
    faults.hide_reads_ending(Some("/messages"));
    let (social, mut told) = live(&h, 2).await;
    let (account, place) = (h.account(), channel_uri(&away, &group, &channel));
    assert!(h.messages(&place).is_empty());
    faults.refuse_ws_auth(true);
    faults.drop_sockets();
    told.until("the session ending", |e| {
        matches!(e, LiveEvent::Disconnected { .. })
    })
    .await;
    faults.hide_reads_ending(None);
    let held = faults.hold_answers_ending("/messages");
    let sync = syncing(&h);
    held.caught(1).await;
    post(1);
    let _none = faults.hold_answers_ending("/no such path");
    faults.hide_reads_ending(Some("/messages"));
    faults.refuse_ws_auth(false);
    told.caught_up(1).await;
    drop(held);
    sync.await.unwrap().unwrap();
    faults.hide_reads_ending(None);
    let last = away.post_as(&dan, &group, &channel, "last").id.to_string();
    told.until("the last", |e| is_new(e, &last)).await;
    social.go_offline(&account).await.unwrap();
    let (_social, _told) = go_live(&h, 2).await;
    all_older(&h, &place).await;
    assert_eq!(h.messages(&place).len(), 7);
}
