//! Avatars (§6.3): the picture a user's profile names, cached as other
//! media is.
//!
//! An avatar has no attachment id, so it is kept as the user's
//! (`@handle`) at their home provider. Its URL is stable while the profile
//! uses it (§6.3), so the cached picture is served until it is older than
//! [`super::MediaOptions::avatar_ttl`]; then the profile is read again, and
//! the picture fetched again only if the profile names another.

use postrinch_ofscp::ofscp_core::Actor;
use postrinch_store::{SocialAccount, SocialAccountState, social_account_key};

use super::fetch::{CachedMedia, MediaRef, fetch_key};
use super::now_ms;
use crate::{Social, SocialResult, parse_actor};

impl Social {
    /// `user`'s avatar, as `actor`'s account sees it; `None` when their
    /// profile has none. Served from the cache while it is fresh enough,
    /// else read from the profile at `user`'s home provider (a signed
    /// request, which their privacy settings may refuse).
    pub async fn fetch_avatar(&self, actor: &str, user: &str) -> SocialResult<Option<CachedMedia>> {
        let me = parse_actor(actor)?;
        let user = parse_actor(user)?;
        let account = self.account(&me).await?;
        let wanted = avatar_ref(&user, String::new());
        let _fetching = self
            .media
            .fetching
            .hold(fetch_key(&account.actor, &wanted))
            .await;
        let (name, issuer, id) = (
            account.actor.clone(),
            wanted.issuer.clone(),
            wanted.id.clone(),
        );
        let kept = self
            .blocking(move |store| store.social_media(&name, &issuer, &id))
            .await?;
        let ttl = i64::try_from(self.media.options.avatar_ttl.as_millis()).unwrap_or(i64::MAX);
        if let Some(kept) = &kept
            && kept
                .fetched
                .is_some_and(|at| now_ms().saturating_sub(at) < ttl)
            && let Some(hit) = self
                .cached(&account.actor, &avatar_ref(&user, kept.url.clone()))
                .await?
        {
            return Ok(Some(hit));
        }

        let identity = self.identity(&account).await?;
        let client = self.client(&identity, user.domain());
        let profile = client.profile(&user).await;
        let profile = self.checked(&identity, &client, profile).await?;
        let Some(url) = profile.avatar else {
            if kept.is_some() {
                // The picture goes from the cache when nothing else names it.
                let (name, issuer, id) = (account.actor.clone(), wanted.issuer, wanted.id);
                self.blocking(move |store| store.remove_social_media(&name, &issuer, &id))
                    .await?;
            }
            return Ok(None);
        };
        let wanted = avatar_ref(&user, url);
        // The same picture, still cached: good for another while.
        if kept.is_some_and(|k| k.url == wanted.url)
            && let Some(mut hit) = self.cached(&account.actor, &wanted).await?
        {
            hit.media.fetched = Some(now_ms());
            if self.keep_if_cached(&hit.media).await? {
                return Ok(Some(hit));
            }
        }
        self.fetch_into_cache(&account.actor, &wanted, u64::MAX, &|_| {})
            .await
            .map(Some)
    }
}

impl Social {
    /// `user`'s avatar as the window shows it beside what they wrote,
    /// read as one of the accounts here sees it ([`looks_at`]); `None`
    /// when their profile has none, or there is no account here to look
    /// with. A user's base profile, avatar and all, is given to every
    /// viewer (§6.2), so whichever account looks sees the same picture.
    pub async fn fetch_avatar_seen(&self, user: &str) -> SocialResult<Option<CachedMedia>> {
        let user = parse_actor(user)?;
        let accounts = self.blocking(|store| store.social_accounts()).await?;
        let Some(account) = looks_at(&accounts, &user) else {
            return Ok(None);
        };
        self.fetch_avatar(&account, &user.to_string()).await
    }
}

/// Which of `accounts` reads `user`'s avatar: always the same one, so that
/// it is cached once. `user`'s own account first while it can sign: its
/// cached picture is the one forgotten when it changes (a profile sent,
/// or one changed on another device, [`Social::forget_avatar`]). Then one
/// that can sign at `user`'s own provider (a request that stays there),
/// before one elsewhere; else one that cannot sign now, which still
/// serves the picture it cached.
fn looks_at(accounts: &[SocialAccount], user: &Actor) -> Option<String> {
    let parsed = |a: &SocialAccount| Actor::canonicalize(&a.actor).ok();
    // In any spelling, as the store keys accounts.
    let user_key = social_account_key(&user.to_string());
    let own = |a: &&SocialAccount| social_account_key(&a.actor) == user_key;
    let at_home = |a: &&SocialAccount| parsed(a).is_some_and(|me| me.domain() == user.domain());
    let active = |a: &&SocialAccount| a.state == SocialAccountState::Active;
    let account = (accounts.iter().filter(active).find(own))
        .or_else(|| accounts.iter().filter(active).find(at_home))
        .or_else(|| accounts.iter().find(active))
        .or_else(|| accounts.first())?;
    Some(account.actor.clone())
}

impl Social {
    /// Forget `user`'s cached avatar as `account` sees it, so the next
    /// [`Social::fetch_avatar`] reads their profile again rather than
    /// serving a picture it no longer names (once the account changed its
    /// own, say).
    pub(crate) async fn forget_avatar(&self, account: &str, user: &Actor) -> SocialResult<()> {
        let wanted = avatar_ref(user, String::new());
        // After a fetch under way, which could keep the old one again.
        let _fetching = self.media.fetching.hold(fetch_key(account, &wanted)).await;
        let (name, issuer, id) = (account.to_owned(), wanted.issuer, wanted.id);
        self.blocking(move |store| store.remove_social_media(&name, &issuer, &id))
            .await
    }
}

/// `user`'s avatar at `url`, as media to fetch.
fn avatar_ref(user: &Actor, url: String) -> MediaRef {
    MediaRef {
        issuer: user.domain().to_string(),
        id: format!("@{}", user.handle()),
        url,
        mime: None,
        size: None,
        hash: None,
        width: None,
        height: None,
        duration_ms: None,
        poster: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn account(actor: &str, state: SocialAccountState) -> SocialAccount {
        SocialAccount {
            actor: actor.into(),
            state,
            profile: None,
            settings: None,
            key_id: None,
            added: None,
            read_guessed: Default::default(),
            keeps_read_markers: false,
        }
    }

    fn looks(accounts: &[SocialAccount], user: &str) -> Option<String> {
        looks_at(accounts, &Actor::canonicalize(user).unwrap())
    }

    #[test]
    fn an_account_that_signs_at_the_users_provider_looks_first() {
        use SocialAccountState::{Active, NeedsSignIn};
        let accounts = [
            account("ann@a.example", Active),
            account("bea@b.example", NeedsSignIn),
            account("cyd@b.example", Active),
        ];
        assert_eq!(
            looks(&accounts, "tom@b.example").as_deref(),
            Some("cyd@b.example")
        );
        // None at their provider: the first that signs.
        assert_eq!(
            looks(&accounts, "tom@c.example").as_deref(),
            Some("ann@a.example")
        );
        // None that signs: one that still serves what it cached.
        let signed_out = [account("bea@b.example", NeedsSignIn)];
        assert_eq!(
            looks(&signed_out, "tom@c.example").as_deref(),
            Some("bea@b.example")
        );
        assert_eq!(looks(&[], "tom@c.example"), None);
    }

    /// The account whose own picture changed forgets it as itself; another
    /// account at its provider, listed first, would serve the old one.
    #[test]
    fn a_users_own_account_reads_their_avatar_while_it_signs() {
        use SocialAccountState::{Active, NeedsSignIn};
        let mut accounts = vec![
            account("ann@b.example", Active),
            account("Bob@b.example", Active),
        ];
        assert_eq!(
            looks(&accounts, "bob@b.example").as_deref(),
            Some("Bob@b.example")
        );
        accounts[1].state = NeedsSignIn;
        assert_eq!(
            looks(&accounts, "bob@b.example").as_deref(),
            Some("ann@b.example")
        );
    }
}
