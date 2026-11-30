//! The profile (the plan's row 14): a new name, about line and picture
//! sent home, the picture uploaded first, and the provider's answer kept
//! on the account.

use postrinch_store::{AvatarChange, DraftMedia, ProfileChange, SocialChange};

use super::{outbox, send};
use crate::common::{Home, home};
use crate::media::{bytes, uploads};

/// Queue `change` as Ada's profile change, under `client_id`.
fn queue_profile(h: &Home, client_id: &str, change: ProfileChange) {
    h.social
        .store()
        .queue_social_change(
            &h.account(),
            client_id,
            None,
            &SocialChange::Profile(change),
            1,
        )
        .expect("queued");
}

/// The profile kept on Ada's account.
fn kept_profile(h: &Home) -> serde_json::Value {
    h.social
        .store()
        .social_account(&h.account())
        .unwrap()
        .expect("Ada's account")
        .profile
        .expect("a profile kept")
}

#[tokio::test]
async fn a_new_name_about_line_and_picture_reach_home() {
    let h = home().await;
    h.add().await;
    let picture = bytes(9, 4096);
    let blob = h.social.store().put_social_kept_bytes(&picture).unwrap();
    queue_profile(
        &h,
        "p1",
        ProfileChange {
            display_name: Some("Ada L.".into()),
            bio: Some("Counting engines".into()),
            avatar: Some(AvatarChange::Set {
                media: DraftMedia::Kept {
                    blob,
                    name: "avatar.png".into(),
                    mime: Some("image/png".into()),
                },
            }),
        },
    );
    let sent = send(&h).await;
    assert_eq!((sent.sent, sent.failed, sent.refused), (1, 0, 0));
    assert!(outbox(&h).is_empty());
    assert_eq!(uploads(&h.provider), 1);

    let kept = kept_profile(&h);
    assert_eq!(kept["displayName"], "Ada L.");
    assert_eq!(kept["bio"], "Counting engines");
    let avatar = kept["avatar"].as_str().expect("an avatar URL");
    assert!(avatar.starts_with("https://"), "{avatar}");
    // Read back from home, the picture is the one uploaded.
    let account = h.account();
    let fetched = h
        .social
        .fetch_avatar(&account, &account)
        .await
        .unwrap()
        .expect("an avatar at home");
    assert_eq!(fetched.bytes, picture);

    // Another picture: the cached one is not served in its place.
    let other = bytes(3, 2048);
    let blob = h.social.store().put_social_kept_bytes(&other).unwrap();
    queue_profile(
        &h,
        "p2",
        ProfileChange {
            avatar: Some(AvatarChange::Set {
                media: DraftMedia::Kept {
                    blob,
                    name: "avatar.png".into(),
                    mime: Some("image/png".into()),
                },
            }),
            ..ProfileChange::default()
        },
    );
    assert_eq!(send(&h).await.sent, 1);
    let fetched = h
        .social
        .fetch_avatar(&account, &account)
        .await
        .unwrap()
        .expect("the new avatar");
    assert_eq!(fetched.bytes, other);
    assert_eq!(kept_profile(&h)["displayName"], "Ada L.");
}

#[tokio::test]
async fn a_removed_picture_is_cleared_and_the_name_kept() {
    let h = home().await;
    h.add().await;
    queue_profile(
        &h,
        "p1",
        ProfileChange {
            display_name: Some("Ada".into()),
            ..ProfileChange::default()
        },
    );
    assert_eq!(send(&h).await.sent, 1);
    queue_profile(
        &h,
        "p2",
        ProfileChange {
            avatar: Some(AvatarChange::Remove),
            ..ProfileChange::default()
        },
    );
    assert_eq!(send(&h).await.sent, 1);
    let kept = kept_profile(&h);
    assert_eq!(kept["displayName"], "Ada");
    assert!(kept.get("avatar").is_none_or(serde_json::Value::is_null));
    assert_eq!(uploads(&h.provider), 0);
}

fn named(name: &str) -> ProfileChange {
    ProfileChange {
        display_name: Some(name.into()),
        ..ProfileChange::default()
    }
}

#[tokio::test]
async fn an_older_change_tried_again_does_not_land_over_a_newer_one() {
    let h = home().await;
    h.add().await;
    queue_profile(&h, "p1", named("First"));
    queue_profile(&h, "p2", named("Second"));
    // The first is taken, but its answer is lost.
    h.provider.faults().drop_answers("PATCH", "/profile", 1);
    let sent = send(&h).await;
    assert_eq!((sent.sent, sent.failed), (0, 1));
    assert_eq!(send(&h).await.sent, 2);
    assert_eq!(kept_profile(&h)["displayName"], "Second");
}
