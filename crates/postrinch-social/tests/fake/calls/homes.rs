//! A conversation across two providers (§9.7 *The host*): its direct call
//! is hosted at the callee's home, which may be either person's, so it is
//! found and joined at either.

use postrinch_ofscp::ofscp_core::wire::CallState;
use postrinch_ofscp_fake::{CallHosting, FakeProvider};
use postrinch_social::{CallNews, JoinOptions, Social};

use super::{add, news, quick};
use crate::common::{Home, PASSWORD, home, in_time};
use crate::live::options;

/// Ada at home, Erin on a provider of her own, both hosting calls and
/// both added to one engine, and their conversation.
struct Apart {
    h: Home,
    away: FakeProvider,
    social: Social,
    ada: String,
    erin: String,
    dm: String,
}

async fn apart() -> Apart {
    let h = home().await;
    h.provider.host_calls(quick(CallHosting::mesh()));
    let away = FakeProvider::start().await.unwrap();
    away.host_calls(quick(CallHosting::mesh()));
    let erin = away.add_user("erin", PASSWORD).to_string();
    h.add().await;
    add(&h.social, &erin).await;
    let social = h.social.clone().with_live_options(options());
    let ada = h.account();
    let dm = in_time(social.start_conversation(&ada, &erin))
        .await
        .expect("Ada's conversation");
    let theirs = in_time(social.start_conversation(&erin, &ada))
        .await
        .expect("Erin's conversation");
    assert_eq!(dm, theirs, "one conversation, kept for each");
    Apart {
        h,
        away,
        social,
        ada,
        erin,
        dm,
    }
}

/// `caller` rings `callee`, whose home hosts the call at `host`; the
/// callee finds the call there and joins it, which answers it.
async fn rung_and_answered(a: &Apart, caller: &str, callee: &str, host: &FakeProvider) {
    let host = host.authority().to_string();
    let (calling, mut calling_news) =
        in_time(a.social.join_call(caller, &a.dm, JoinOptions::default()))
            .await
            .expect("the call rings");
    assert_eq!(calling.host(), host, "hosted at the callee's home");
    assert_eq!(calling.call().state, CallState::Ringing);

    let place = in_time(a.social.call_place(callee, &a.dm)).await.unwrap();
    assert_eq!(place.host, host, "the callee finds it at its own home");
    let read = in_time(a.social.read_call(callee, &a.dm)).await.unwrap();
    assert_eq!(read.map(|c| c.id), Some(calling.call().id));

    let (answered, _news) = in_time(a.social.join_call(callee, &a.dm, JoinOptions::default()))
        .await
        .expect("the callee joins");
    assert_eq!(answered.host(), host);
    assert_eq!(
        answered.call().id,
        calling.call().id,
        "the same call, not one more"
    );
    assert_eq!(answered.call().state, CallState::Active);
    news(&mut calling_news, |n| {
        matches!(n, CallNews::Joined(_)).then_some(())
    })
    .await;
    assert_eq!(calling.call().state, CallState::Active);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_call_to_me_is_found_at_my_home() {
    let a = apart().await;
    rung_and_answered(&a, &a.erin, &a.ada, &a.h.provider).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_call_to_them_is_found_at_their_home() {
    let a = apart().await;
    rung_and_answered(&a, &a.ada, &a.erin, &a.away).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_call_at_one_home_is_found_when_the_other_fails() {
    let a = apart().await;
    let (calling, _news) = in_time(a.social.join_call(&a.erin, &a.dm, JoinOptions::default()))
        .await
        .expect("Erin rings Ada");
    // Erin's home cannot say whether it has a call: Ada's has the ring.
    a.away.faults().answer_ending("/call", 500, None);
    let read = in_time(a.social.read_call(&a.ada, &a.dm)).await;
    assert_eq!(
        read.expect("read at Ada's home").map(|c| c.id),
        Some(calling.call().id)
    );
}
