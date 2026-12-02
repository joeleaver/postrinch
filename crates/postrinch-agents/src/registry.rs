//! The agents file: who may connect and which accounts each sees.
//!
//! `<config>/postrinch/agents.json`, on this computer only, written whole
//! (to a temporary file, then renamed) and readable by its owner alone.
//! A key is `postrinch_agent_<id>_<secret>`; the file keeps only its
//! SHA-256, so a key is shown once, when the agent is made, and never again.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use postrinch_model::{EmailAddress, Timestamp};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::setup::App;

const KEY_PREFIX: &str = "postrinch_agent_";
/// A last use is written at most this often.
const TOUCH_EVERY_MS: i64 = 60_000;

#[derive(Debug, thiserror::Error)]
pub enum RegistryError {
    #[error("the agents file {path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("the agents file {path} does not read: {source}")]
    Parse {
        path: PathBuf,
        source: serde_json::Error,
    },
    #[error("there is already an agent named {0:?}")]
    NameTaken(String),
    #[error("an agent needs a name")]
    NoName,
}

/// Which accounts an agent sees.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reach {
    /// Every account, those added later included.
    Every,
    Only(Vec<EmailAddress>),
}

/// An agent, as the file keeps it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Agent {
    pub id: String,
    pub name: String,
    pub reach: Reach,
    pub created: Timestamp,
    pub last_used: Option<Timestamp>,
    /// Where Postrinch put its entry, when the person connected the app from
    /// Postrinch rather than by hand.
    #[serde(default)]
    pub setup: Option<Setup>,
    /// The agents this one took the place of, by id, theirs included: rules
    /// that asked them ask this one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub replaces: Vec<String>,
    key_sha256: String,
}

impl Agent {
    /// Whether `key` is this agent's.
    pub fn holds_key(&self, key: &str) -> bool {
        let hash = hex(&Sha256::digest(key.as_bytes()));
        same(hash.as_bytes(), self.key_sha256.as_bytes())
    }
}

/// An agent made but not saved yet ([`Agents::mint`]).
#[derive(Debug)]
pub struct Pending {
    pub agent: Agent,
    /// Its key, which is not kept.
    pub key: String,
}

/// An app's settings entry Postrinch wrote for an agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Setup {
    pub app: App,
    pub entry: String,
}

#[derive(Default, Serialize, Deserialize)]
struct File {
    agents: Vec<Agent>,
}

/// The agents, as last read from their file.
pub struct Agents {
    path: PathBuf,
    agents: Vec<Agent>,
}

impl Agents {
    /// Where the agents file lives.
    pub fn default_path() -> Option<PathBuf> {
        dirs::config_dir().map(|d| d.join("postrinch").join("agents.json"))
    }

    /// Read the agents file; none yet is no agents.
    pub fn load(path: &Path) -> Result<Self, RegistryError> {
        let agents = match std::fs::read(path) {
            Ok(bytes) => {
                let file: File =
                    serde_json::from_slice(&bytes).map_err(|source| RegistryError::Parse {
                        path: path.to_owned(),
                        source,
                    })?;
                file.agents
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(source) => {
                return Err(RegistryError::Io {
                    path: path.to_owned(),
                    source,
                });
            }
        };
        Ok(Self {
            path: path.to_owned(),
            agents,
        })
    }

    pub fn list(&self) -> &[Agent] {
        &self.agents
    }

    /// Make an agent. Returns it and its key, which is not kept: show it
    /// to the person now.
    pub fn create(&mut self, name: &str, reach: Reach) -> Result<(Agent, String), RegistryError> {
        let pending = self.mint(name, reach, &[])?;
        let key = pending.key.clone();
        let (agent, _) = self.commit(pending, None)?;
        Ok((agent, key))
    }

    /// An agent to make in place of the agents `retire` names (by id),
    /// with its key, not saved yet: nothing changes until [`Self::commit`].
    /// Its name may be one of theirs, as they will be gone.
    pub fn mint(
        &self,
        name: &str,
        reach: Reach,
        retire: &[String],
    ) -> Result<Pending, RegistryError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(RegistryError::NoName);
        }
        if self
            .agents
            .iter()
            .any(|a| a.name.eq_ignore_ascii_case(name) && !retire.contains(&a.id))
        {
            return Err(RegistryError::NameTaken(name.to_owned()));
        }
        let id = hex(&random::<16>());
        let key = format!(
            "{KEY_PREFIX}{id}_{}",
            URL_SAFE_NO_PAD.encode(random::<32>())
        );
        let agent = Agent {
            id,
            name: name.to_owned(),
            reach,
            created: now(),
            last_used: None,
            setup: None,
            replaces: self
                .agents
                .iter()
                .filter(|a| retire.contains(&a.id))
                .flat_map(|a| std::iter::once(a.id.clone()).chain(a.replaces.iter().cloned()))
                .collect(),
            key_sha256: hex(&Sha256::digest(key.as_bytes())),
        };
        Ok(Pending { agent, key })
    }

    /// Save a minted agent, with where its entry went, and remove the
    /// agents it replaces, in one save: their keys stop working and rules
    /// that asked them ask it. Returns it and the agents removed.
    pub fn commit(
        &mut self,
        pending: Pending,
        setup: Option<Setup>,
    ) -> Result<(Agent, Vec<Agent>), RegistryError> {
        let before = self.agents.clone();
        let mut agent = pending.agent;
        agent.setup = setup;
        let (retired, kept): (Vec<Agent>, Vec<Agent>) = std::mem::take(&mut self.agents)
            .into_iter()
            .partition(|a| agent.replaces.contains(&a.id));
        self.agents = kept;
        self.agents.push(agent.clone());
        if let Err(e) = self.save() {
            // Nothing changed on disk: nor here.
            self.agents = before;
            return Err(e);
        }
        Ok((agent, retired))
    }

    /// The agent `id` names: that agent, or the one that took its place.
    pub fn get(&self, id: &str) -> Option<&Agent> {
        self.agents.iter().find(|a| a.id == id).or_else(|| {
            self.agents
                .iter()
                .find(|a| a.replaces.iter().any(|r| r == id))
        })
    }

    /// Remove an agent by id or name. Its key stops working at once.
    pub fn remove(&mut self, id_or_name: &str) -> Result<Option<Agent>, RegistryError> {
        let Some(at) = self
            .agents
            .iter()
            .position(|a| a.id == id_or_name || a.name.eq_ignore_ascii_case(id_or_name))
        else {
            return Ok(None);
        };
        let removed = self.agents.remove(at);
        self.save()?;
        Ok(Some(removed))
    }

    /// `base`, or `base 2`, `base 3`…: a name no agent has yet.
    pub fn free_name(&self, base: &str) -> String {
        self.free_name_ignoring(base, &[])
    }

    /// A name free once the agents `ignore` names (by id) are gone: those a
    /// new agent will replace.
    pub fn free_name_ignoring(&self, base: &str, ignore: &[String]) -> String {
        let taken = |n: &str| {
            self.agents
                .iter()
                .any(|a| a.name.eq_ignore_ascii_case(n) && !ignore.contains(&a.id))
        };
        let base = base.trim();
        if !taken(base) {
            return base.to_owned();
        }
        (2..)
            .map(|i| format!("{base} {i}"))
            .find(|n| !taken(n))
            .expect("some number is free")
    }

    /// Change which accounts an agent sees. Takes effect on its next call.
    pub fn set_reach(&mut self, id: &str, reach: Reach) -> Result<(), RegistryError> {
        if let Some(agent) = self.agents.iter_mut().find(|a| a.id == id) {
            agent.reach = reach;
            self.save()?;
        }
        Ok(())
    }

    /// Take accounts that were removed from what agents see: an agent that
    /// saw only those then sees none. Returns whether any agent saw one.
    pub fn forget_accounts(
        &mut self,
        gone: impl Fn(&EmailAddress) -> bool,
    ) -> Result<bool, RegistryError> {
        let mut changed = false;
        for agent in &mut self.agents {
            if let Reach::Only(accounts) = &mut agent.reach {
                let before = accounts.len();
                accounts.retain(|a| !gone(a));
                changed |= accounts.len() != before;
            }
        }
        if changed {
            self.save()?;
        }
        Ok(changed)
    }

    /// Record where Postrinch put an agent's entry.
    pub fn set_setup(&mut self, id: &str, setup: Option<Setup>) -> Result<(), RegistryError> {
        if let Some(agent) = self.agents.iter_mut().find(|a| a.id == id) {
            agent.setup = setup;
            self.save()?;
        }
        Ok(())
    }

    /// The agent a key belongs to.
    pub fn find_by_key(&self, key: &str) -> Option<&Agent> {
        let rest = key.strip_prefix(KEY_PREFIX)?;
        let (id, _) = rest.split_once('_')?;
        let agent = self.agents.iter().find(|a| a.id == id)?;
        agent.holds_key(key).then_some(agent)
    }

    /// Note that an agent was used now, at most once a minute.
    pub fn touch(&mut self, id: &str) -> Result<(), RegistryError> {
        let now = now();
        let Some(agent) = self.agents.iter_mut().find(|a| a.id == id) else {
            return Ok(());
        };
        if agent
            .last_used
            .is_some_and(|t| now.as_millis() - t.as_millis() < TOUCH_EVERY_MS)
        {
            return Ok(());
        }
        agent.last_used = Some(now);
        self.save()
    }

    fn save(&self) -> Result<(), RegistryError> {
        let io = |source| RegistryError::Io {
            path: self.path.clone(),
            source,
        };
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir).map_err(io)?;
        }
        let file = File {
            agents: self.agents.clone(),
        };
        let bytes = serde_json::to_vec_pretty(&file).expect("agents serialize");
        let tmp = self.path.with_extension("json.tmp");
        let mut out = owner_only(&tmp).map_err(io)?;
        out.write_all(&bytes).map_err(io)?;
        out.sync_all().map_err(io)?;
        drop(out);
        std::fs::rename(&tmp, &self.path).map_err(io)
    }
}

/// A new file only its owner can read.
fn owner_only(path: &Path) -> std::io::Result<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)
}

/// Compare without stopping at the first difference.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn random<const N: usize>() -> [u8; N] {
    let mut bytes = [0u8; N];
    rand::fill(&mut bytes[..]);
    bytes
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn now() -> Timestamp {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64);
    Timestamp::from_millis(millis)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_finds_its_agent_until_it_is_removed() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("agents.json");
        let mut agents = Agents::load(&path).unwrap();
        let work = EmailAddress::parse("work@example.org").unwrap();
        let (agent, key) = agents
            .create("Claude Desktop", Reach::Only(vec![work]))
            .unwrap();
        assert!(key.starts_with("postrinch_agent_"));
        assert!(matches!(
            agents.create("claude desktop", Reach::Every),
            Err(RegistryError::NameTaken(_))
        ));

        let again = Agents::load(&path).unwrap();
        assert_eq!(again.find_by_key(&key).map(|a| &a.id), Some(&agent.id));
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(
            !text.contains(&key[key.len() - 20..]),
            "the key is not kept"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }

        let mut wrong = key.clone();
        wrong.pop();
        wrong.push(if key.ends_with('A') { 'B' } else { 'A' });
        assert!(again.find_by_key(&wrong).is_none());
        assert!(again.find_by_key("postrinch_agent_nope_x").is_none());

        assert_eq!(agents.free_name("claude desktop"), "claude desktop 2");
        assert_eq!(agents.free_name("Cursor"), "Cursor");
        agents.set_reach(&agent.id, Reach::Every).unwrap();
        let setup = Setup {
            app: App::Claude,
            entry: "postrinch-claude-desktop".into(),
        };
        agents.set_setup(&agent.id, Some(setup.clone())).unwrap();
        let again = Agents::load(&path).unwrap();
        assert_eq!(again.list()[0].reach, Reach::Every);
        assert_eq!(again.list()[0].setup, Some(setup));

        agents.remove("Claude Desktop").unwrap().unwrap();
        assert!(Agents::load(&path).unwrap().find_by_key(&key).is_none());
    }

    #[test]
    fn a_removed_account_goes_from_what_agents_see() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("agents.json");
        let mut agents = Agents::load(&path).unwrap();
        let [gone, here] =
            ["gone@example.org", "here@example.org"].map(|a| EmailAddress::parse(a).unwrap());
        let both = Reach::Only(vec![gone.clone(), here.clone()]);
        agents.create("Both", both).unwrap();
        agents
            .create("One", Reach::Only(vec![gone.clone()]))
            .unwrap();
        agents.create("All", Reach::Every).unwrap();
        assert!(agents.forget_accounts(|a| *a == gone).unwrap());
        assert!(!agents.forget_accounts(|a| *a == gone).unwrap());

        let again = Agents::load(&path).unwrap();
        let reach: Vec<_> = again.list().iter().map(|a| a.reach.clone()).collect();
        // Never every account, which an agent that saw one was not given.
        let expected = [
            Reach::Only(vec![here]),
            Reach::Only(Vec::new()),
            Reach::Every,
        ];
        assert_eq!(reach, expected);
        assert!(!std::fs::read_to_string(&path).unwrap().contains("gone@"));
    }
}
