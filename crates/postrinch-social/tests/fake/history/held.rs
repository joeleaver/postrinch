//! What happens to a message between the reading of a page that has it and
//! the keeping of that page.

use postrinch_ofscp::ofscp_core::LocalId;
use postrinch_store::SocialChange;

use super::races::{edit, like};
use super::{Scroll, in_time};
use crate::outbox::{chat, queue};

#[tokio::test]
async fn a_newest_page_does_not_undo_what_came_while_it_was_on_its_way() {
    let s = Scroll::synced(10).await;
    let bob = s.bob_client().await;
    let (social, mut told) = s.go_live().await;
    told.caught_up(1).await;
    let all = s.h.provider.messages(&s.group, &s.channel);
    let [edited, deleted, liked] = [&all[0].id, &all[1].id, &all[2].id];

    let hold = s.h.provider.faults().hold_answers_ending("/messages");
    let (other, account) = (s.h.social.clone(), s.h.account());
    let sync = tokio::spawn(async move { in_time(other.sync(&account)).await });
    hold.caught(1).await;
    edit(&s, &bob, edited).await;
    bob.delete_message(&s.group, &s.channel, deleted)
        .await
        .expect("deleted");
    like(&s, &bob, liked).await;
    s.post(1);
    let new = s.there(0, 1).remove(0);
    told.until("the new message", |e| crate::live::is_new(e, &new))
        .await;
    let during = s.stored();
    drop(hold);
    sync.await.unwrap().unwrap();

    let kept = s.h.messages(&s.place);
    let find = |id: &LocalId| kept.iter().find(|m| m.id == id.as_str()).expect("kept");
    assert_eq!(find(edited).message["content"]["text"], "better");
    assert!(find(deleted).deleted);
    assert_eq!(find(liked).reactions.len(), 1);
    assert_eq!(s.stored().cursors, during.cursors, "nor is its top lowered");
    assert_eq!(s.kept(), s.there(0, 11));
    social.go_offline(&s.h.account()).await.unwrap();
}

#[tokio::test]
async fn a_backfill_does_not_undo_what_was_kept_while_it_read() {
    let s = Scroll::new(10).await;
    s.h.add().await;
    queue(&s.h, "c1", &s.place, &chat("mine", None));
    s.sync().await;
    s.h.social.send_outbox(&s.h.account()).await.unwrap();
    let mine = s.h.messages(&s.place);
    let mine = mine.iter().find(|m| m.author == s.h.account()).unwrap();
    s.post(20);
    s.h.provider.faults().set_replay_limit(Some(0));
    let hold = s.h.provider.faults().hold_answers_ending("/messages");
    let (_social, mut told) = s.go_live().await;
    hold.caught(1).await;
    let delete = SocialChange::Delete {
        message: mine.id.clone(),
    };
    queue(&s.h, "c2", &s.place, &delete);
    s.h.social.send_outbox(&s.h.account()).await.unwrap();
    let is_deleted = || {
        let kept = s.h.messages(&s.place);
        kept.iter().find(|m| m.id == mine.id).unwrap().deleted
    };
    assert!(is_deleted());
    drop(hold);
    told.caught_up(1).await;
    assert!(is_deleted());
    assert_eq!(s.kept(), s.there(0, 31));
}
