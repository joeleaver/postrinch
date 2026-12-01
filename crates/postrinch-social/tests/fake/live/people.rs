//! People's names, from their profiles at their own providers (§6.2).

use postrinch_social::LiveEvent;

use super::dms::away;
use super::live;
use crate::common::home;

#[tokio::test]
async fn a_persons_name_is_their_profiles() {
    let h = home().await;
    let away = away(&h).await;
    away.provider.name_user(&away.erin, "Erin Vale");
    let (social, mut told) = live(&h, 1).await;
    let (ada, erin) = (h.account(), away.erin.to_string());
    assert_eq!(social.person(&ada, &erin), None);
    social.learn_person(&ada, &erin).await.unwrap();
    told.until(
        "Erin's name",
        |e| matches!(e, LiveEvent::Person { user, .. } if *user == erin),
    )
    .await;
    let person = social.person(&ada, &erin).expect("read");
    assert_eq!(person.name.as_deref(), Some("Erin Vale"));
    // Read lately: it is not read again.
    away.provider.name_user(&away.erin, "Someone else");
    social.learn_person(&ada, &erin).await.unwrap();
    assert_eq!(social.person(&ada, &erin), Some(person));
}

#[tokio::test]
async fn someone_there_is_no_profile_of_has_no_name() {
    let h = home().await;
    let away = away(&h).await;
    let (social, _told) = live(&h, 1).await;
    let nobody = format!("nobody@{}", away.provider.authority());
    assert!(social.learn_person(&h.account(), &nobody).await.is_err());
    assert_eq!(social.person(&h.account(), &nobody), None);
}
