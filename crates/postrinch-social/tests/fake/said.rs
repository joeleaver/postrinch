//! What the person is told when a provider cannot be reached, is busy, or
//! refuses a change: plain sentences, never a status, a code or what the
//! HTTP library saw.

use postrinch_social::{SocialError, said};

use crate::common::{channel_uri, home};
use crate::outbox::{chat, outbox, queue, send};

/// Whether `text` carries none of what is for the log. The provider's
/// authority, `at`, is said and is left out: the fake's port is random and
/// may hold a status's digits.
fn plain(text: &str, at: &str) {
    let text = &text.replace(at, "");
    for raw in [
        "error sending request",
        "answered 4",
        "answered 5",
        "403",
        "429",
        "503",
        "forbidden",
        "too_many_requests",
        "service_unavailable",
        "{",
    ] {
        assert!(!text.contains(raw), "{raw:?} in {text:?}");
    }
    assert!(text.ends_with('.'), "{text:?}");
}

#[tokio::test]
async fn an_unreachable_provider_is_said_plainly() {
    let h = home().await;
    // A server that hangs up on everyone.
    let server = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = server.local_addr().unwrap().to_string();
    tokio::spawn(async move { while server.accept().await.is_ok() {} });

    let error = h
        .social
        .look_up(&format!("someone@{at}"))
        .await
        .unwrap_err();
    assert!(
        matches!(
            &error,
            SocialError::Transport(postrinch_ofscp::Error::Network { .. })
        ),
        "{error:?}"
    );
    let text = said(&error);
    plain(&text, &at);
    assert!(
        text.starts_with(&format!("{at} could not be reached.")),
        "{text}"
    );
}

#[tokio::test]
async fn a_busy_provider_is_said_plainly() {
    let h = home().await;
    h.add().await;
    h.provider.faults().fail_next(10, None);
    let error = h.social.sync(&h.account()).await.unwrap_err();
    let text = said(&error);
    let at = h.provider.authority().to_string();
    plain(&text, &at);
    assert_eq!(
        text,
        format!("{at} is busy just now. Try again in a while.")
    );
}

#[tokio::test]
async fn a_refused_change_keeps_a_sentence_for_the_person() {
    let h = home().await;
    let (_bob, group, channel) = h.bob_with_group();
    let place = channel_uri(&h.provider, &group, &channel);
    h.add().await;

    h.provider
        .faults()
        .answer_ending("/messages", 403, Some("forbidden"));
    queue(&h, "c1", &place, &chat("hello", None));
    let sent = send(&h).await;
    assert_eq!(sent.refused, 1);
    let kept = outbox(&h);
    assert!(kept[0].refused);
    let error = kept[0].error.clone().expect("why it was refused");
    let at = h.provider.authority().to_string();
    plain(&error, &at);
    // The fake's own words follow, in quotes.
    assert!(
        error.starts_with(&format!("{at} does not allow this: “")),
        "{error}"
    );
}
