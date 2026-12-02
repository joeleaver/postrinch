//! The people of the groups an account is in.

use crate::common::{PASSWORD, group_uri, home};

#[tokio::test]
async fn groupmates_are_everyone_else_in_the_groups_joined() {
    let h = home().await;
    let (_, group, _) = h.bob_with_group();
    h.add().await;
    let bob = h.provider.actor("bob").to_string();
    let uri = group_uri(&h.provider, &group);
    let mates = h.social.groupmates(&h.account()).await.expect("read");
    assert_eq!(mates.len(), 1, "not Ada: {mates:?}");
    assert_eq!(mates[0].user, bob);
    assert_eq!(mates[0].group, uri);
    assert!(mates[0].group_name.is_some());
}

#[tokio::test]
async fn groupmates_are_read_page_after_page() {
    let h = home().await;
    let (_, group, _) = h.bob_with_group();
    for n in 0..120 {
        let name = format!("user{n}");
        let actor = h.provider.add_user(&name, PASSWORD);
        h.provider.add_member(&group, &actor, "member");
    }
    h.add().await;
    let mates = h.social.groupmates(&h.account()).await.expect("read");
    assert_eq!(mates.len(), 121);
}

#[tokio::test]
async fn a_group_whose_provider_does_not_answer_is_passed_over() {
    let h = home().await;
    h.bob_with_group();
    h.add().await;
    h.provider.faults().fail_reads_ending(Some("/members"));
    let mates = h.social.groupmates(&h.account()).await.expect("read");
    assert!(mates.is_empty());
}
