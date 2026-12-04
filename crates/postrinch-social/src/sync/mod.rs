//! The first sync of an account (docs/ofscp.md, "Sync engine"; the plan's
//! PR 8): what a new computer needs to show the account.
//!
//! 1. The home provider: its discovery document and clock, the person's
//!    profile and notification settings, and the read markers (§7.7).
//!    The last two a provider may leave out (§7.7, §10.2, §12): without
//!    markers, places read by their own ([`places::Marker`]).
//! 2. The places ([`places`]): every readable channel of every group the
//!    home provider lists the person in (§6.5), on whichever provider
//!    hosts it; channels followed without joining (§7.6); and private
//!    conversations (§7.4).
//! 3. Each place's newest page of messages ([`pages`]), read or unread as
//!    the read marker says. History beyond it is fetched on scrolling, and
//!    what happens next arrives live (the plan's PR 9).
//!
//! Writes are upserts by id, so a sync run again refreshes what it finds
//! and keeps what is local to a place (its cursors, its notices). What is
//! gone is forgotten, on the answers that say so and no other ([`gone`]).
//! A signature the home provider refuses stops the sync and puts the
//! account in the state that says why. Any other refusal, of a signature
//! by another provider (it may not have fetched the new key yet) or a
//! `403` or `404` of any kind, leaves out, and leaves alone, what was
//! asked for.

mod gone;
mod outside;
pub(crate) mod pages;
mod places;
mod unconfirmed;
pub(crate) mod walks;

pub(crate) mod message;

pub(crate) use gone::forget_group;
pub(crate) use places::IfUnreadable;

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use postrinch_ofscp::http::Client;
use postrinch_ofscp::ofscp_core::Authority;
use postrinch_ofscp::{Endpoint, Identity};
use postrinch_store::{SocialAccount, SocialAccountState, SocialProvider};

use crate::{Social, SocialResult, parse_actor, refused};

/// What a sync kept.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Synced {
    /// Groups the person is in.
    pub groups: usize,
    /// Channels and conversations.
    pub places: usize,
    /// Messages kept or refreshed.
    pub messages: usize,
    /// Groups and channels left out: no longer there, or not readable.
    pub skipped: usize,
}

impl Social {
    /// Sync `actor`'s account: its profile, groups, places and each
    /// place's newest page. An account that must sign in again (or whose
    /// clock is off) is refused with the reason.
    pub async fn sync(&self, actor: &str) -> SocialResult<Synced> {
        let actor = parse_actor(actor)?;
        let _held = self.hold(&actor).await;
        let account = self.account(&actor).await?;
        let identity = self.identity(&account).await?;
        self.sync_as(&account, &identity, Pages::All).await
    }

    /// Sync `account`, signing as `identity`, fetching the newest page of
    /// the places `pages` says.
    pub(crate) async fn sync_as(
        &self,
        account: &SocialAccount,
        identity: &Arc<Identity>,
        pages: Pages,
    ) -> SocialResult<Synced> {
        let mut run = Run::new(self, identity);
        run.home(account, pages).await?;
        let targets = run.places().await?;
        for target in &targets {
            // A guess home's markers can correct now is corrected by them
            // against the newest page, which only a fetch makes sure of.
            if pages == Pages::Unresumable && !run.corrects(target) && run.resumable(target).await?
            {
                run.mark_read(target).await?;
                continue;
            }
            let reached = run.page(target).await?;
            run.correct(target, reached).await?;
        }
        run.record_providers().await?;
        Ok(run.synced)
    }
}

/// Which places a sync fetches the newest page of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Pages {
    /// Every place, in the account's first sync, adding it.
    First,
    /// Every place: a sync the person asks for.
    All,
    /// Only places live events cannot resume (§7.1): those with no cursor
    /// yet. The rest catch up by subscribing from their cursors, which
    /// replays what was missed or says to backfill it (`live`).
    Unresumable,
}

/// One sync under way.
pub(crate) struct Run<'a> {
    social: &'a Social,
    /// The person's accounts, read once a page needs them: what they
    /// wrote is read.
    mine: Option<crate::mine::Mine>,
    identity: Arc<Identity>,
    /// The signed client for the home provider.
    home: Client,
    /// Every provider talked to, whose discovery and clock are kept.
    providers: BTreeSet<Authority>,
    /// The home provider's read markers, by scope id (a channel's local
    /// id, or a dmId): the newest message read, `None` for none (§7.7).
    markers: HashMap<String, Option<String>>,
    /// Whether what is there is read in places first seen that home has no
    /// marker for: in the account's first sync, from a home provider that
    /// keeps no markers.
    guess_reads: bool,
    /// Whether home gave its markers, which correct the read state of the
    /// places an earlier sync guessed ([`Self::guess_reads`]).
    marks_known: bool,
    /// The places whose read state an earlier sync guessed.
    guessed: HashSet<String>,
    /// Groups (by URI) and places (by id) whose provider's answer did not
    /// say what became of them: what is kept of them stays as it is.
    spared: HashSet<String>,
    /// Places listed whose record here does not read: left as they are,
    /// with their messages, and not taken for gone.
    unreadable: HashSet<String>,
    /// Providers other than home that refused this account's signature in
    /// this sync: a key or clock trouble that may clear up, and says
    /// nothing of whether the person is in their groups
    /// ([`Run::unconfirmed`]).
    unsigned: HashSet<Authority>,
    synced: Synced,
}

/// How a request for something a sync may leave out was answered.
pub(crate) enum Reach<T> {
    Got(T),
    /// The answer says it is gone, for this account at least.
    Gone,
    /// Refused, and that says nothing of what was asked for: what is kept
    /// of it stays.
    Refused,
}

impl<T> Reach<T> {
    fn got(self) -> Option<T> {
        match self {
            Reach::Got(value) => Some(value),
            Reach::Gone | Reach::Refused => None,
        }
    }
}

impl<'a> Run<'a> {
    /// A sync of `identity`'s account.
    pub(crate) fn new(social: &'a Social, identity: &Arc<Identity>) -> Self {
        let mut providers = BTreeSet::new();
        providers.insert(identity.actor().domain().clone());
        Run {
            social,
            identity: Arc::clone(identity),
            home: social.client(identity, identity.actor().domain()),
            providers,
            markers: HashMap::new(),
            guess_reads: false,
            marks_known: false,
            guessed: HashSet::new(),
            mine: None,
            spared: HashSet::new(),
            unreadable: HashSet::new(),
            unsigned: HashSet::new(),
            synced: Synced::default(),
        }
    }

    /// Whether `target` has a cursor live events resume from.
    async fn resumable(&self, target: &places::Target) -> SocialResult<bool> {
        let (account, place) = (self.actor(), target.place.clone());
        let kept = self
            .social
            .blocking(move |store| store.social_place(&account, &place))
            .await?;
        Ok(kept.is_some_and(|p| p.cursors.side(false).resume().is_some()))
    }

    /// Move a resumed place's read marker to where the home provider's
    /// is now (it may have moved on another device while this one was
    /// offline): messages up to it become read, in its twins too.
    async fn mark_read(&self, target: &places::Target) -> SocialResult<()> {
        let places::Marker::Provider(Some(id)) = &target.marker else {
            return Ok(());
        };
        let (account, place, id) = (self.actor(), target.place.clone(), id.clone());
        let moved = self
            .social
            .blocking(move |store| {
                crate::live::twin_marks::move_with_twins(store, &account, &place, &id)
            })
            .await?;
        crate::live::markers::tell_moved(self.social, moved);
        Ok(())
    }

    /// Whether `target`'s read state is a guess home's markers correct in
    /// this sync.
    fn corrects(&self, target: &places::Target) -> bool {
        self.marks_known && self.guessed.contains(&target.place)
    }

    /// Read `target` as home's marker says, where an earlier sync guessed
    /// what of it was read; `reached` says its newest page was just kept.
    /// What the person read here since is unread again: never the other
    /// way. Home's markers list no marker for a scope with nothing read,
    /// or one it keeps none for: either way, nothing of it is known read.
    async fn correct(&self, target: &places::Target, reached: bool) -> SocialResult<()> {
        if !self.corrects(target) {
            return Ok(());
        }
        let read = match &target.marker {
            places::Marker::Provider(read) => read.clone(),
            places::Marker::Own => None,
            // A channel elsewhere, never guessed; or a place seen for the
            // first time again: not the place guessed.
            places::Marker::FirstSight | places::Marker::Guess => return Ok(()),
        };
        let (account, place) = (self.actor(), target.place.clone());
        self.social
            .blocking(move |store| {
                store.correct_social_read_guess(&account, &place, read.as_deref(), reached)
            })
            .await?;
        Ok(())
    }

    /// The account's actor, as stored.
    fn actor(&self) -> String {
        self.identity.actor().to_string()
    }

    /// The signed client for `authority`, noting the provider as one
    /// talked to.
    fn client_for(&mut self, authority: &Authority) -> Client {
        self.providers.insert(authority.clone());
        self.social.client(&self.identity, authority)
    }

    /// Whether `client` is for the home provider.
    fn is_home(&self, client: &Client) -> bool {
        client.provider().endpoint().authority() == self.identity.actor().domain()
    }

    /// A signed request's answer; a signature the home provider refuses
    /// marks the account ([`Social::checked`]).
    async fn checked<T>(
        &self,
        client: &Client,
        result: postrinch_ofscp::Result<T>,
    ) -> SocialResult<T> {
        self.social.checked(&self.identity, client, result).await
    }

    /// The answer of the home provider to a read of the account's own that
    /// every provider must offer (§12): a `404` means that it does not
    /// ([`crate::SocialError::NotOffered`]), never that there is nothing to list.
    async fn offered<T>(
        &self,
        what: &'static str,
        result: postrinch_ofscp::Result<T>,
    ) -> SocialResult<T> {
        match self.checked(&self.home, result).await {
            Err(error) if crate::outbox::outcome::is_not_found(&error) => {
                Err(crate::SocialError::NotOffered {
                    domain: self.identity.actor().domain().to_string(),
                    what,
                })
            }
            answer => answer,
        }
    }

    /// The answer of the home provider to a read of what a provider may
    /// leave out (§7.7, §10.2): `None` for a `404`, that it does.
    async fn optional<T>(&self, result: postrinch_ofscp::Result<T>) -> SocialResult<Option<T>> {
        match self.checked(&self.home, result).await {
            Err(error) if crate::outbox::outcome::is_not_found(&error) => Ok(None),
            answer => answer.map(Some),
        }
    }

    /// A signed request's answer, unless it is out of reach (`403`, `404`)
    /// or another provider refused the signature, which is counted as
    /// skipped and says nothing of what was asked for.
    async fn reachable<T>(
        &mut self,
        client: &Client,
        result: postrinch_ofscp::Result<T>,
    ) -> SocialResult<Reach<T>> {
        self.reachable_unless(client, result, false).await
    }

    /// The same, of an answer whose refusal, if it is one, says that what
    /// was asked for is `gone`.
    async fn reachable_unless<T>(
        &mut self,
        client: &Client,
        result: postrinch_ofscp::Result<T>,
        gone: bool,
    ) -> SocialResult<Reach<T>> {
        let unsigned =
            |error| !self.is_home(client) && refused::account_state(client, error).is_some();
        let reach = match &result {
            Err(_) if gone => Reach::Gone,
            Err(error) if unsigned(error) => {
                let provider = client.provider().endpoint().authority().clone();
                self.unsigned.insert(provider);
                Reach::Refused
            }
            Err(error) if refused::is_out_of_reach(error) => Reach::Refused,
            _ => return self.checked(client, result).await.map(Reach::Got),
        };
        if let Err(error) = result {
            tracing::info!(actor = %self.actor(), %error, "left out of the sync");
        }
        self.synced.skipped += 1;
        Ok(reach)
    }

    /// The person's profile, settings and read markers, from home, for a
    /// sync of `pages`.
    async fn home(&mut self, account: &SocialAccount, pages: Pages) -> SocialResult<()> {
        let home = self.home.clone();
        let me = self.offered("your account", home.me().await).await?;
        if account.state == SocialAccountState::ClockSkewed {
            // Home answered a signed request: the clock is right again.
            let (name, key_id) = (account.actor.clone(), account.key_id.clone());
            self.social
                .blocking(move |store| {
                    store.change_social_account(&name, |a| {
                        if a.key_id == key_id {
                            a.state = SocialAccountState::Active;
                        }
                    })
                })
                .await?;
        }
        let notices = self.optional(home.notification_settings().await).await?;
        let markers = self.optional(home.read_markers().await).await?;
        // Home keeps no markers, or failed to give them now: a `404` does
        // not tell these apart. Only adding the account takes what is there
        // as read; else places read by their own, unread where they have
        // none. Once markers come, they correct the guess.
        self.guess_reads = markers.is_none() && pages == Pages::First;
        self.marks_known = markers.is_some();
        self.guessed = account.read_guessed.iter().cloned().collect();
        self.markers = markers
            .into_iter()
            .flat_map(|markers| markers.scopes)
            .map(|s| {
                let read = s.last_read_message_id.map(|id| id.to_string());
                (s.scope_id.to_string(), read)
            })
            .collect();
        let keeps_markers = self.marks_known;
        let profile = serde_json::to_value(&me.profile).ok();
        let settings = notices.and_then(|n| serde_json::to_value(&n).ok());
        // A picture changed on another device is not served from the cache.
        let avatar = |profile: &Option<serde_json::Value>| {
            profile
                .as_ref()
                .and_then(|p| p.get("avatar")?.as_str().map(str::to_owned))
        };
        if avatar(&profile) != avatar(&account.profile) {
            let me = crate::parse_actor(&account.actor)?;
            self.social.forget_avatar(&account.actor, &me).await?;
        }
        let name = account.actor.clone();
        self.social
            .blocking(move |store| {
                store.change_social_account(&name, |a| {
                    a.profile = profile;
                    // Not offered now says nothing of what was kept before.
                    a.settings = settings.or(a.settings.take());
                    // Markers given say home keeps them; none given says
                    // nothing (a `404` may be a fault of the moment).
                    a.keeps_read_markers |= keeps_markers;
                })
            })
            .await?;
        Ok(())
    }

    /// Keep each provider talked to: its discovery document and how far
    /// its clock is from this one's.
    async fn record_providers(&mut self) -> SocialResult<()> {
        for authority in std::mem::take(&mut self.providers) {
            let provider = self
                .social
                .transport
                .provider(Endpoint::new(authority.clone()));
            let discovery = match provider.discover().await {
                Ok(discovery) => discovery,
                // Kept for display only: a provider that served the sync
                // but not its document now is tried again next sync.
                Err(error) => {
                    tracing::info!(%authority, %error, "no discovery document");
                    continue;
                }
            };
            let record = SocialProvider {
                domain: authority.to_string(),
                discovery: serde_json::to_value(&discovery).unwrap_or_default(),
                capabilities: serde_json::to_value(&discovery.capabilities).unwrap_or_default(),
                clock_offset_ms: provider.clock().offset_secs().saturating_mul(1000),
            };
            self.social
                .blocking(move |store| store.put_social_provider(&record))
                .await?;
        }
        Ok(())
    }
}
