//! Conforming targets (§4.4.2 *Targets*) and repeated query parameters
//! (§2.5): what is signed is what is sent, the fake refusing any target
//! URL parsing would change; and what cannot be sent so is refused here,
//! before anything goes out. A parameter the provider defines may repeat.

use ofscp_core::DmId;
use ofscp_core::wire::{Paged, Reaction, ReactionPut};
use postrinch_ofscp::http::{Direction, PageRequest, Query};
use postrinch_ofscp::{EndpointError, Error};
use postrinch_ofscp_fake::Authentication;

use crate::common::{requests_to, world};

#[tokio::test]
async fn a_dot_reaction_key_is_refused_before_anything_is_sent() {
    let w = world().await;
    let actor = w.alice.identity().actor().clone();
    let posted = w.provider.post_as(&actor, &w.group, &w.channel, "hello");
    let dm = DmId::derive(&actor, &w.provider.actor("bob"));
    let before = w.provider.requests().len();
    for key in [".", ".."] {
        let put = w
            .alice
            .put_reaction(
                &w.group,
                &w.channel,
                &posted.id,
                key,
                &ReactionPut::default(),
            )
            .await;
        assert!(
            matches!(put, Err(Error::Endpoint(EndpointError::DotSegment { .. }))),
            "PUT {key:?}: {put:?}"
        );
        let removed = w
            .alice
            .remove_reaction(&w.group, &w.channel, &posted.id, key)
            .await;
        assert!(
            matches!(
                removed,
                Err(Error::Endpoint(EndpointError::DotSegment { .. }))
            ),
            "DELETE {key:?}: {removed:?}"
        );
        let dm_put = w
            .alice
            .put_dm_reaction(&dm, &posted.id, key, &ReactionPut::default())
            .await;
        assert!(
            matches!(
                dm_put,
                Err(Error::Endpoint(EndpointError::DotSegment { .. }))
            ),
            "DM PUT {key:?}: {dm_put:?}"
        );
        let dm_removed = w.alice.remove_dm_reaction(&dm, &posted.id, key).await;
        assert!(
            matches!(
                dm_removed,
                Err(Error::Endpoint(EndpointError::DotSegment { .. }))
            ),
            "DM DELETE {key:?}: {dm_removed:?}"
        );
    }
    assert_eq!(w.provider.requests().len(), before, "nothing was sent");
}

#[tokio::test]
async fn a_key_that_url_parsing_would_rewrite_goes_encoded_and_signed() {
    let w = world().await;
    let actor = w.alice.identity().actor().clone();
    let posted = w.provider.post_as(&actor, &w.group, &w.channel, "hello");
    // `^` must go as `%5E`; `'` as is in a path; `{`, `}`, `` ` `` and `\`
    // are what parsing would change; `%2e` would be a dot unencoded.
    let key = "it's ^{`\\}%2e";
    let reaction = w
        .alice
        .put_reaction(
            &w.group,
            &w.channel,
            &posted.id,
            key,
            &ReactionPut::default(),
        )
        .await
        .expect("the add is verified and done");
    assert_eq!(reaction.key, key);
    let sent = w
        .provider
        .requests()
        .into_iter()
        .rfind(|r| r.method == "PUT")
        .expect("the PUT");
    assert!(
        sent.path
            .ends_with("/reactions/it%27s%20%5E%7B%60%5C%7D%252e"),
        "{}",
        sent.path
    );
    assert!(matches!(
        sent.authentication,
        Authentication::Verified { .. }
    ));
    let listed: Paged<Reaction> = w
        .alice
        .reactions(&w.group, &w.channel, &posted.id, &PageRequest::newest())
        .await
        .unwrap();
    assert!(listed.items.iter().any(|r| r.key == key));
}

#[tokio::test]
async fn a_cursor_with_a_quote_goes_as_27_and_is_signed_as_sent() {
    let w = world().await;
    let page = PageRequest::after("it's^a cursor", Direction::Forward).limit(5);
    // The cursor is not one the fake gave, so its answer may be a
    // problem; what matters is that the signature over the target holds.
    let _ = w.alice.messages(&w.group, &w.channel, &page).await;
    let path = format!(
        "/api/groups/{}/channels/{}/messages",
        w.group.as_str(),
        w.channel.as_str()
    );
    let [sent] = &requests_to(&w.provider, &path)[..] else {
        panic!("one GET of the messages");
    };
    assert_eq!(
        sent.query.as_deref(),
        Some("cursor=it%27s%5Ea+cursor&direction=forward&limit=5")
    );
    assert!(
        matches!(sent.authentication, Authentication::Verified { .. }),
        "{:?}",
        sent.authentication
    );
}

#[tokio::test]
async fn a_parameter_given_twice_is_refused_before_anything_is_sent() {
    let w = world().await;
    let before = w.provider.requests().len();
    let query = Query::new().with("limit", "5").with("limit", "9");
    let refused = w
        .alice
        .get::<serde_json::Value>("/api/discover".to_owned(), query)
        .await;
    assert!(
        matches!(
            &refused,
            Err(Error::Endpoint(EndpointError::RepeatedParameter { name, .. })) if name == "limit"
        ),
        "{refused:?}"
    );
    assert_eq!(w.provider.requests().len(), before, "nothing was sent");
}

#[tokio::test]
async fn a_parameter_the_provider_defines_may_be_given_twice() {
    let w = world().await;
    let query = Query::new().repeatable("tag", "b").repeatable("tag", "a");
    w.alice
        .get::<serde_json::Value>("/api/me".to_owned(), query)
        .await
        .unwrap();
    let [sent] = &requests_to(&w.provider, "/api/me")[..] else {
        panic!("one GET of the account");
    };
    assert_eq!(sent.query.as_deref(), Some("tag=b&tag=a"));
    assert!(
        matches!(sent.authentication, Authentication::Verified { .. }),
        "{:?}",
        sent.authentication
    );
}
