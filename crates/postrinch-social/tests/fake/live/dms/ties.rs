//! Messages of a conversation held at two providers (§7.4) and made in
//! one instant: which came first is the order they arrived in live, and
//! a sync reading both providers' pages after leaves it so. Each page
//! gives the order of its own provider's messages alone.

use postrinch_ofscp_fake::FakeProvider;
use postrinch_social::MessageChange;

use super::{away, is, started, to};
use crate::common::home;
use crate::outbox::{chat, kept_sent, queue, until_sent};

/// Stop both providers' clocks in one second: all they write after is of
/// that second.
fn stop_together(a: &FakeProvider, b: &FakeProvider) {
    loop {
        a.faults().stop_clock(true);
        b.faults().stop_clock(true);
        if a.now().as_second() == b.now().as_second() {
            return;
        }
        a.faults().stop_clock(false);
        b.faults().stop_clock(false);
    }
}

#[tokio::test]
async fn messages_of_one_instant_held_apart_keep_the_order_they_came_in() {
    let h = home().await;
    let away = away(&h).await;
    let (social, mut told, place) = started(&h, &away).await;
    stop_together(&h.provider, &away.provider);

    // What Ada sends is held at Erin's provider, what Erin sends at home.
    // The first to come is held by the provider that sorts last, so that
    // ordering them by provider would turn them round.
    let ada_first = away.provider.authority() > h.provider.authority();
    let mut came = Vec::new();
    for ada in [ada_first, !ada_first] {
        if ada {
            queue(&h, "a1", &place, &chat("from Ada", None));
            social.outbox_changed(&h.account());
            until_sent(&h).await;
            came.push(kept_sent(&h, &place, "a1").id);
        } else {
            let sent = to(&h.ada, "e1", "from Erin", None);
            let posted = away.erin_at_ada.send_dm(&away.dm, &sent).await.unwrap();
            let id = posted.message().id.to_string();
            told.until("Erin's message", |e| is(e, &id, MessageChange::New))
                .await;
            came.push(id);
        }
    }
    let newest_first = || -> Vec<(i64, String)> {
        h.social
            .store()
            .social_place_messages(&h.account(), &place)
            .unwrap()
            .into_iter()
            .map(|m| (m.created, m.id))
            .collect()
    };
    let live = newest_first();
    assert_eq!(live.len(), 2, "{live:#?}");
    assert_eq!(live[0].0, live[1].0, "made in one instant");
    let ids =
        |kept: &[(i64, String)]| -> Vec<String> { kept.iter().map(|(_, id)| id.clone()).collect() };
    let expected: Vec<String> = came.iter().rev().cloned().collect();
    assert_eq!(ids(&live), expected, "as they came");

    social.sync(&h.account()).await.expect("sync");
    assert_eq!(ids(&newest_first()), expected, "as they came, after a sync");
}
