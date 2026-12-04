//! Places with no run read by several at once: a page read before what was
//! missed is no place to begin a run from, nor what joins one begun above.

use postrinch_ofscp::ofscp_core::ObjectUri;
use postrinch_ofscp::ofscp_core::wire::GroupPointerRequest;
use postrinch_ofscp_fake::FakeProvider;
use postrinch_social::{LiveEvent, OlderPage, SocialError, SocialResult};
use postrinch_store::{NewestPage, PlaceCursors, Stamp};
use tokio::task::JoinHandle;

use super::strays::all_older;
use super::{Scroll, in_time, until};
use crate::common::{Home, PASSWORD, channel_uri, group_uri, home};
use crate::live::{is_new, live};

/// An ask, running by itself.
pub fn asking(s: &Scroll) -> JoinHandle<Result<OlderPage, SocialError>> {
    let (social, account, place) = (s.h.social.clone(), s.h.account(), s.place.clone());
    tokio::spawn(async move { in_time(social.fetch_older(&account, &place)).await })
}

/// A sync, running by itself.
pub fn syncing(h: &Home) -> JoinHandle<SocialResult<()>> {
    let (social, account) = (h.social.clone(), h.account());
    tokio::spawn(async move { in_time(social.sync(&account)).await.map(|_| ()) })
}

/// Scrolled to the beginning, all `n` messages there are here.
async fn assert_all(s: &Scroll, n: usize) {
    s.all_older().await;
    assert_eq!((s.kept().len(), s.kept()), (n, s.there(0, n)));
    assert!(!s.has_older().await);
}

#[tokio::test]
async fn a_backfill_above_a_gap_under_a_run_just_begun_is_tried_again() {
    // A newest page with no messages: no run, and a cursor to resume from.
    let s = Scroll::synced(10).await;
    s.change_cursors(|c| {
        let side = c.side_mut(false);
        let resume = side.resume().map(str::to_owned);
        side.forgotten(Stamp::fresh());
        let asked = side.clone();
        let page = NewestPage {
            marks: Vec::new(),
            next: resume.clone(),
            resume,
        };
        assert!(side.begin(&asked, page, Stamp::fresh()));
    });
    let faults = s.h.provider.faults();
    faults.set_replay_limit(Some(0));
    let older = faults.hold_answers_ending("/messages");
    let ask = asking(&s);
    older.caught(1).await;
    s.post(70);
    let newest = faults.hold_answers_ending("/messages");
    let (_social, mut told) = s.go_live().await;
    newest.caught(1).await;
    // The run begins with the page read before them.
    drop(older);
    ask.await.unwrap().unwrap();
    drop(newest);
    // The newest of what was missed is told by the walk that is tried
    // again too, so all of it is waited for.
    let last = s.there(0, 1).remove(0);
    told.until("the last", |e| is_new(e, &last)).await;
    until(&s.h, "all that was missed", || s.kept().len() >= 80).await;
    assert_all(&s, 80).await;
}

#[tokio::test]
async fn a_whole_history_read_before_a_run_began_above_a_gap_is_not_its_end() {
    let s = Scroll::synced(10).await;
    s.change_cursors(|c| {
        c.side_mut(false).forgotten(Stamp::fresh());
    });
    let faults = s.h.provider.faults();
    let hold = faults.hold_answers_ending("/messages");
    let sync = syncing(&s.h);
    hold.caught(1).await;
    s.post(70);
    // Nothing more is held.
    drop(faults.hold_answers_ending("/no such path"));
    s.older().await.unwrap();
    drop(hold);
    sync.await.unwrap().unwrap();
    assert_all(&s, 80).await;
}

#[tokio::test]
async fn an_ask_made_before_events_came_begins_no_run() {
    let s = Scroll::synced(10).await;
    // Never read, live while it cannot be, with an event that came before
    // the ask has its page.
    s.change_cursors(|c| *c = PlaceCursors::default());
    let faults = s.h.provider.faults();
    let hold = faults.hold_answers_ending("/messages");
    let ask = asking(&s);
    hold.caught(1).await;
    s.post(70);
    faults.hide_reads_ending(Some("/messages"));
    let (_social, mut told) = s.go_live().await;
    told.caught_up(1).await;
    s.post(1);
    let last = s.there(0, 1).remove(0);
    told.until("the last", |e| is_new(e, &last)).await;
    faults.hide_reads_ending(None);
    drop(hold);
    ask.await.unwrap().unwrap();
    assert_all(&s, 81).await;
}

#[tokio::test]
async fn a_sync_made_before_events_came_begins_no_run() {
    // At another provider, whose session connects while a sync runs.
    let h = home().await;
    let away = FakeProvider::start().await.unwrap();
    let dan = away.add_user("dan", PASSWORD);
    let group = away.create_group(&dan, "Away");
    let channel = away.create_channel(&group, "general");
    away.add_member(&group, &h.ada, "member");
    let uri = ObjectUri::canonicalize(&group_uri(&away, &group)).unwrap();
    let pointer = GroupPointerRequest { role: None };
    in_time(h.phone.put_group_pointer(&uri, &pointer))
        .await
        .unwrap();
    let post = |n: usize| {
        for i in 0..n {
            away.post_as(&dan, &group, &channel, &format!("message {i}"));
        }
    };
    post(10);
    let (social, mut told) = live(&h, 2).await;
    let (account, place) = (h.account(), channel_uri(&away, &group, &channel));
    let faults = away.faults();
    faults.refuse_ws_auth(true);
    faults.drop_sockets();
    told.until("the session ending", |e| {
        matches!(e, LiveEvent::Disconnected { .. })
    })
    .await;
    // Only now: the session could have read it again, leaving the sync
    // nothing to ask for.
    h.social
        .store()
        .change_social_place(&account, &place, |p| p.cursors = PlaceCursors::default())
        .unwrap();
    let hold = faults.hold_answers_ending("/messages");
    let sync = syncing(&h);
    hold.caught(1).await;
    post(70);
    faults.hide_reads_ending(Some("/messages"));
    faults.refuse_ws_auth(false);
    told.caught_up(1).await;
    let last = away.post_as(&dan, &group, &channel, "last").id.to_string();
    told.until("the last", |e| is_new(e, &last)).await;
    faults.hide_reads_ending(None);
    drop(hold);
    sync.await.unwrap().unwrap();
    in_time(social.go_offline(&account)).await.unwrap();
    all_older(&h, &place).await;
    assert_eq!(h.messages(&place).len(), 81);
    let has_older = in_time(h.social.has_older(&account, &place)).await;
    assert!(!has_older.unwrap());
}
