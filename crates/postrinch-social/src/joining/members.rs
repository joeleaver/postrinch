//! Who is in the groups an account is in (§5.7), asked of each group's
//! provider and kept nowhere: the people the window offers to write to.

use postrinch_ofscp::http::PageRequest;
use postrinch_store::GroupFound;

use crate::paging::next_page;
use crate::{Social, SocialResult, parse_actor};

/// How many pages of one group's members are read at most. A person of a
/// group larger than that is found by their address.
const PAGES: usize = 10;

/// Someone an account shares a group with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Groupmate {
    /// Their actor, `handle@domain`.
    pub user: String,
    /// What they are called in the group, where they set it.
    pub nickname: Option<String>,
    /// The group's URI.
    pub group: String,
    /// Its name, where it gives one.
    pub group_name: Option<String>,
}

impl Social {
    /// Everyone in the groups `actor` is in, `actor` left out: one entry
    /// for each group shared. A group whose provider does not answer, or
    /// keeps its members to itself, is passed over.
    pub async fn groupmates(&self, actor: &str) -> SocialResult<Vec<Groupmate>> {
        let actor = parse_actor(actor)?;
        let account = self.account(&actor).await?;
        let key = account.actor.clone();
        let groups = self
            .blocking(move |store| store.social_groups(&key))
            .await?;
        let mut mates = Vec::new();
        for group in groups {
            if group.found != GroupFound::Member {
                continue;
            }
            let name = group
                .group
                .get("name")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned);
            match self.members_of(&account.actor, &group.uri).await {
                Ok(members) => mates.extend(
                    members
                        .into_iter()
                        .filter(|(user, _)| !user.eq_ignore_ascii_case(&account.actor))
                        .map(|(user, nickname)| Groupmate {
                            user,
                            nickname,
                            group: group.uri.clone(),
                            group_name: name.clone(),
                        }),
                ),
                Err(error) => {
                    tracing::debug!(group = %group.uri, %error, "its members could not be read");
                }
            }
        }
        Ok(mates)
    }

    /// The members of a group, with what each is called there.
    async fn members_of(
        &self,
        actor: &str,
        group: &str,
    ) -> SocialResult<Vec<(String, Option<String>)>> {
        let at = self.at_group(actor, group).await?;
        let mut members = Vec::new();
        let mut page = PageRequest::newest();
        for _ in 0..PAGES {
            let found = at.client.members(&at.id, &page).await;
            let found = self.checked(&at.identity, &at.client, found).await?;
            members.extend(
                found
                    .items
                    .iter()
                    .map(|m| (m.user.to_string(), m.display_name_override.clone())),
            );
            match next_page(&found, &page) {
                Some((_, after)) => page = after,
                None => break,
            }
        }
        Ok(members)
    }
}
