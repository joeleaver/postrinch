//! Adding an account, signing it in again, and removing it.

use postrinch_ofscp::ofscp_core::ObjectUri;
use postrinch_ofscp::ofscp_core::wire::GroupPointerRequest;
use postrinch_ofscp_fake::{Authentication, FakeProvider};
use postrinch_social::{Revocation, SocialError};
use postrinch_store::SocialAccountState;

use crate::common::{DEVICE, PASSWORD, channel_uri, group_uri, home};

#[tokio::test]
async fn adding_registers_a_key_and_signs_every_request_with_it() {
    let h = home().await;
    let added = h.add().await;
    assert_eq!(added.account.state, SocialAccountState::Active);
    let key_id = added.account.key_id.clone().expect("the key's id is kept");
    let entry = h.key_entry().expect("the key is in the keychain");
    assert!(entry.contains(&key_id), "{entry}");

    let keys = h.device_keys().await;
    let ours = keys
        .iter()
        .find(|k| k.key_id == key_id)
        .expect("registered");
    assert_eq!(ours.device_name, DEVICE);

    // Every request of the first sync is signed with the new key, and the
    // fake checked each signature.
    let signed: Vec<_> = h
        .provider
        .requests()
        .into_iter()
        .filter(|r| r.path.starts_with("/api/me"))
        .collect();
    assert!(!signed.is_empty());
    for request in signed {
        assert_eq!(
            request.authentication,
            Authentication::Verified {
                actor: h.ada.clone(),
                key_id: key_id.clone(),
            },
            "{}",
            request.path
        );
    }
}

#[tokio::test]
async fn a_wrong_password_keeps_nothing() {
    let h = home().await;
    let found = h.social.look_up(&h.account()).await.unwrap();
    let error = h.social.add(&found, "not the password").await.unwrap_err();
    assert!(
        matches!(error, SocialError::WrongPassword { .. }),
        "{error}"
    );
    assert!(h.social.store().social_accounts().unwrap().is_empty());
    assert!(h.key_entry().is_none());
    assert_eq!(h.device_keys().await.len(), 1, "only the phone's");
}

/// Each read of the account's own that a provider must offer (§12), missing
/// there: the error names it, and nothing is kept.
#[tokio::test]
async fn a_provider_without_a_required_read_is_named_and_keeps_nothing() {
    for (path, missing) in [
        ("/api/me", "your account"),
        ("/api/me/follows", "the list of channels you follow"),
        ("/api/me/groups", "the list of your groups"),
        ("/api/me/dms", "the list of your private conversations"),
    ] {
        let h = home().await;
        h.provider.faults().hide_reads_ending(Some(path));
        let found = h.social.look_up(&h.account()).await.unwrap();
        let error = h.social.add(&found, PASSWORD).await.unwrap_err();
        match &error {
            SocialError::NotOffered { domain, what } => {
                assert_eq!(*what, missing);
                assert_eq!(*domain, h.ada.domain().to_string());
            }
            other => panic!("{path}: {other}"),
        }
        assert!(!error.worth_retrying());
        assert!(h.social.store().social_accounts().unwrap().is_empty());
        assert!(h.key_entry().is_none());
        assert_eq!(h.device_keys().await.len(), 1, "only the phone's: {path}");
    }
}

/// A list that stops being offered is no word that what it listed is gone.
#[tokio::test]
async fn everything_is_kept_when_a_required_list_is_no_longer_offered() {
    for path in ["/api/me/groups", "/api/me/follows", "/api/me/dms"] {
        let h = home().await;
        let (bob, group, channel) = h.bob_with_group();
        h.provider.post_as(&bob, &group, &channel, "hello");
        h.add().await;
        let account = h.account();
        let store = h.social.store();
        let groups = store.social_groups(&account).unwrap();
        let places = store.social_places(&account).unwrap();
        let place = channel_uri(&h.provider, &group, &channel);
        let messages = h.messages(&place);
        assert!(!groups.is_empty() && !places.is_empty() && !messages.is_empty());
        h.provider.faults().hide_reads_ending(Some(path));
        let error = h.social.sync(&account).await.unwrap_err();
        assert!(matches!(error, SocialError::NotOffered { .. }), "{error}");
        assert_eq!(store.social_groups(&account).unwrap(), groups, "{path}");
        assert_eq!(store.social_places(&account).unwrap(), places, "{path}");
        assert_eq!(h.messages(&place), messages, "{path}");
    }
}

/// A provider may leave out read markers (§7.7) and notification settings
/// (§10.2): an account there is added and synced all the same.
#[tokio::test]
async fn a_provider_without_the_optional_reads_is_used_without_them() {
    for path in ["/api/me/notification-settings", "/api/me/read-markers"] {
        let h = home().await;
        h.provider.faults().hide_reads_ending(Some(path));
        let (bob, group, channel) = h.bob_with_group();
        h.provider.post_as(&bob, &group, &channel, "first");
        h.add().await;
        h.provider.post_as(&bob, &group, &channel, "second");
        h.social.sync(&h.account()).await.expect(path);
        let place = channel_uri(&h.provider, &group, &channel);
        assert_eq!(h.messages(&place).len(), 2, "{path}");
    }
}

/// Where home keeps no read markers a place reads by its own, and
/// settings kept before stay.
#[tokio::test]
async fn what_is_kept_stays_when_the_optional_reads_stop() {
    let h = home().await;
    let (bob, group, channel) = h.bob_with_group();
    let place = channel_uri(&h.provider, &group, &channel);
    h.provider
        .faults()
        .hide_reads_ending(Some("/api/me/read-markers"));
    h.provider.post_as(&bob, &group, &channel, "before");
    h.add().await;
    let account = h.account();
    h.provider.post_as(&bob, &group, &channel, "after");
    h.social.sync(&account).await.unwrap();
    let unread = |h: &crate::common::Home| -> Vec<_> {
        h.messages(&place).iter().map(|m| m.unread).collect()
    };
    assert_eq!(unread(&h), [false, true], "read when first seen");

    h.provider
        .faults()
        .hide_reads_ending(Some("/api/me/notification-settings"));
    let settings = |h: &crate::common::Home| {
        let store = h.social.store();
        store.social_account(&account).unwrap().unwrap().settings
    };
    let before = settings(&h);
    assert!(before.is_some());
    h.social.sync(&account).await.unwrap();
    assert_eq!(settings(&h), before);
}

#[tokio::test]
async fn a_wrong_password_is_wrong_however_far_off_the_clock_is() {
    let h = home().await;
    h.provider.faults().set_clock_offset(900);
    let found = h.social.look_up(&h.account()).await.unwrap();
    let error = h.social.add(&found, "not the password").await.unwrap_err();
    assert!(
        matches!(error, SocialError::WrongPassword { .. }),
        "{error}"
    );
}

#[tokio::test]
async fn an_account_is_added_once() {
    let h = home().await;
    h.add().await;
    let error = h.social.look_up(&h.account()).await.unwrap_err();
    assert!(matches!(error, SocialError::AlreadyAdded(_)), "{error}");
}

#[tokio::test]
async fn a_failed_first_sync_keeps_nothing_and_revokes_the_key() {
    let h = home().await;
    // A group on a provider that is gone by the time Ada adds her account.
    let away = FakeProvider::start().await.unwrap();
    let group = away.create_group(&h.ada, "Away");
    let uri = ObjectUri::canonicalize(&group_uri(&away, &group)).unwrap();
    h.phone
        .put_group_pointer(&uri, &GroupPointerRequest { role: None })
        .await
        .expect("the pointer");
    drop(away);

    let found = h.social.look_up(&h.account()).await.unwrap();
    let error = h.social.add(&found, PASSWORD).await.unwrap_err();
    assert!(matches!(error, SocialError::Transport(_)), "{error}");
    let store = h.social.store();
    assert!(store.social_accounts().unwrap().is_empty());
    assert!(store.social_places(&h.account()).unwrap().is_empty());
    assert!(store.social_groups(&h.account()).unwrap().is_empty());
    assert!(h.key_entry().is_none());
    assert_eq!(h.device_keys().await.len(), 1, "the new key was revoked");
}

#[tokio::test]
async fn signing_in_again_replaces_the_key_and_revokes_the_old_one() {
    let h = home().await;
    let old = h.add().await.account.key_id.unwrap();
    h.provider.faults().revoke_key(&old);
    let error = h.social.sync(&h.account()).await.unwrap_err();
    assert!(matches!(error, SocialError::Unusable { .. }), "{error}");

    let account = h
        .social
        .sign_in_again(&h.account(), PASSWORD)
        .await
        .expect("signed in again");
    assert_eq!(account.state, SocialAccountState::Active);
    let new = account.key_id.unwrap();
    assert_ne!(new, old);
    assert!(h.key_entry().unwrap().contains(&new));
    let keys = h.device_keys().await;
    assert!(keys.iter().any(|k| k.key_id == new));
    assert!(!keys.iter().any(|k| k.key_id == old));
    h.social.sync(&h.account()).await.expect("syncs again");
}

#[tokio::test]
async fn signing_in_again_with_a_working_key_revokes_it() {
    let h = home().await;
    let old = h.add().await.account.key_id.unwrap();
    let account = h
        .social
        .sign_in_again(&h.account(), PASSWORD)
        .await
        .unwrap();
    let keys = h.device_keys().await;
    assert!(!keys.iter().any(|k| k.key_id == old), "the old key revoked");
    assert!(
        keys.iter()
            .any(|k| Some(&k.key_id) == account.key_id.as_ref())
    );
    assert_eq!(keys.len(), 2, "the phone's and the new one");
}

#[tokio::test]
async fn removing_signs_out_and_forgets_everything() {
    let h = home().await;
    let (bob, group, channel) = h.bob_with_group();
    h.provider.post_as(&bob, &group, &channel, "hello");
    let key_id = h.add().await.account.key_id.unwrap();
    let store = h.social.store();
    assert!(!store.social_places(&h.account()).unwrap().is_empty());

    let removed = h.social.remove(&h.account()).await.expect("removed");
    assert_eq!(removed.revocation, Revocation::Revoked);
    assert!(store.social_accounts().unwrap().is_empty());
    assert!(store.social_places(&h.account()).unwrap().is_empty());
    assert!(store.social_groups(&h.account()).unwrap().is_empty());
    let place = crate::common::channel_uri(&h.provider, &group, &channel);
    assert!(h.messages(&place).is_empty());
    assert!(h.key_entry().is_none());
    assert!(!h.device_keys().await.iter().any(|k| k.key_id == key_id));
}

#[tokio::test]
async fn removing_with_a_key_already_revoked_still_forgets_it() {
    let h = home().await;
    let key_id = h.add().await.account.key_id.unwrap();
    h.provider.faults().revoke_key(&key_id);
    let removed = h.social.remove(&h.account()).await.expect("removed");
    assert_eq!(removed.revocation, Revocation::AlreadyGone);
    assert!(h.social.store().social_accounts().unwrap().is_empty());
    assert!(h.key_entry().is_none());
}

#[tokio::test]
async fn a_refusal_put_down_to_the_clock_does_not_count_the_key_as_revoked() {
    let h = home().await;
    // Further off than signatures allow: refusals are the clock's.
    h.provider.faults().set_clock_offset(400);
    let key_id = h.add().await.account.key_id.unwrap();
    h.provider.faults().revoke_key(&key_id);
    let removed = h.social.remove(&h.account()).await.expect("removed");
    assert!(
        matches!(removed.revocation, Revocation::Failed(_)),
        "{:?}",
        removed.revocation
    );
    assert!(h.social.store().social_accounts().unwrap().is_empty());
}

#[tokio::test]
async fn an_unknown_account_is_refused() {
    let h = home().await;
    let error = h.social.sync(&h.account()).await.unwrap_err();
    assert!(matches!(error, SocialError::NoAccount(_)), "{error}");
    let error = h.social.sync("not an actor").await.unwrap_err();
    assert!(matches!(error, SocialError::NotAnActor { .. }), "{error}");
}

/// Keys in memory whose deletes fail, as a locked keychain's would.
struct Undeletable(postrinch_sync_core::MemorySecrets);

impl postrinch_social::DeviceKeys for Undeletable {
    fn get(&self, key: &str) -> postrinch_sync_core::KeychainResult<Option<String>> {
        self.0.get_key(key)
    }

    fn set(&self, key: &str, entry: &str) -> postrinch_sync_core::KeychainResult<()> {
        self.0.set_key(key, entry)
    }

    fn delete(&self, _: &str) -> postrinch_sync_core::KeychainResult<()> {
        Err(postrinch_sync_core::KeychainError::new(
            "the keychain is locked",
        ))
    }
}

#[tokio::test]
async fn undoing_an_add_forgets_the_account_even_when_the_keychain_fails() {
    let h = home().await;
    let away = FakeProvider::start().await.unwrap();
    let group = away.create_group(&h.ada, "Away");
    let uri = ObjectUri::canonicalize(&group_uri(&away, &group)).unwrap();
    h.phone
        .put_group_pointer(&uri, &GroupPointerRequest { role: None })
        .await
        .unwrap();
    drop(away);
    let keys = std::sync::Arc::new(Undeletable(Default::default()));
    let social = h.social_with_keys(keys);

    let found = social.look_up(&h.account()).await.unwrap();
    assert!(social.add(&found, PASSWORD).await.is_err());
    assert!(social.store().social_accounts().unwrap().is_empty());
    assert_eq!(h.device_keys().await.len(), 1, "the new key was revoked");
}

#[tokio::test]
async fn removing_reports_a_keychain_failure_but_still_forgets_the_account() {
    let h = home().await;
    let keys = std::sync::Arc::new(Undeletable(Default::default()));
    let social = h.social_with_keys(keys);
    let found = social.look_up(&h.account()).await.unwrap();
    social.add(&found, PASSWORD).await.expect("added");
    let error = social.remove(&h.account()).await.unwrap_err();
    assert!(matches!(error, SocialError::Keychain(_)), "{error}");
    assert!(social.store().social_accounts().unwrap().is_empty());
}
