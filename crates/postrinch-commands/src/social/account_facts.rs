//! What Settings › Accounts says of a social account
//! (design/mockups/ofscp-add-account.html, "Added"): its provider, and how
//! many groups, providers and followed channels it has.

use std::collections::BTreeSet;

use postrinch_store::PlaceKind;
use serde::{Deserialize, Serialize};

use super::actor_domain;
use crate::{CommandResult, Commands};

/// What Settings says of a social account, beyond its profile.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SocialAccountFacts {
    /// The home provider's domain.
    pub domain: String,
    /// The software the home provider runs, as its discovery names it;
    /// `None` before discovery is kept.
    pub provider: Option<String>,
    /// The groups the account is a member of.
    pub groups: usize,
    /// How many providers those groups are on.
    pub providers: usize,
    /// The channels it follows.
    pub followed: usize,
}

impl SocialAccountFacts {
    /// "Forumall · forumall.app", or the domain alone.
    pub fn provider_line(&self) -> String {
        match &self.provider {
            Some(name) => format!("{name} · {}", self.domain),
            None => self.domain.clone(),
        }
    }

    /// "3 groups on 2 providers · 8 channels followed".
    pub fn groups_line(&self) -> String {
        let groups = match self.groups {
            1 => "1 group".to_owned(),
            n => format!("{n} groups"),
        };
        let on = match self.providers {
            0 => String::new(),
            1 => " on 1 provider".to_owned(),
            n => format!(" on {n} providers"),
        };
        let followed = match self.followed {
            1 => "1 channel followed".to_owned(),
            n => format!("{n} channels followed"),
        };
        format!("{groups}{on} · {followed}")
    }
}

impl Commands {
    /// What Settings says of `actor`'s account.
    pub fn social_account_facts(&self, actor: &str) -> CommandResult<SocialAccountFacts> {
        let account = self.check_social(actor)?;
        let domain = actor_domain(&account.actor);
        let provider = self
            .store
            .social_provider(&domain)?
            .and_then(|p| {
                p.discovery
                    .pointer("/provider/software/name")
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_owned)
            });
        let member: Vec<_> = self
            .store
            .social_groups(&account.actor)?
            .into_iter()
            .filter(|g| g.role.is_some())
            .collect();
        let providers: BTreeSet<String> = member
            .iter()
            .map(|g| g.provider.to_ascii_lowercase())
            .collect();
        let followed = self
            .store
            .social_places(&account.actor)?
            .iter()
            .filter(|p| p.kind == PlaceKind::Channel && p.followed)
            .count();
        Ok(SocialAccountFacts {
            domain,
            provider,
            groups: member.len(),
            providers: providers.len(),
            followed,
        })
    }
}
