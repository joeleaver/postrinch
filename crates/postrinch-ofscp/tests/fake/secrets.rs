//! An error says nothing of the request's URL, which may hold a secret.

use postrinch_ofscp::{Endpoint, Error};

use crate::common::{signed_in, transport};

#[tokio::test]
async fn an_unreachable_provider_s_error_does_not_tell_the_invite_s_token() {
    let provider = postrinch_ofscp_fake::FakeProvider::start().await.unwrap();
    let transport = transport();
    let alice = signed_in(&transport, &provider, "alice").await;
    // A server that hangs up on everyone.
    let server = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = server.local_addr().unwrap().to_string();
    tokio::spawn(async move { while server.accept().await.is_ok() {} });
    let away = Endpoint::new(ofscp_core::Authority::canonicalize(&at).unwrap());
    let client = transport.client(alice.identity().clone(), away);
    let error = client.redeem_invite("s3cret-token").await.unwrap_err();
    let Error::Network { source, .. } = &error else {
        panic!("{error:?}");
    };
    assert!(source.url().is_none());
    let mut said = format!("{error} {error:?}");
    let mut cause = std::error::Error::source(&error);
    while let Some(c) = cause {
        said += &format!(" {c} {c:?}");
        cause = c.source();
    }
    assert!(!said.contains("s3cret-token"), "{said}");
}
