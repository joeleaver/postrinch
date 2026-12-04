//! Which accounts an agent sees, as the agents file keeps it.

use postrinch_model::EmailAddress;
use serde::{Deserialize, Serialize};

/// Which accounts an agent sees.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reach {
    /// Every account, mail and social, those added later included.
    Every,
    /// These accounts alone: to the agent, the others do not exist.
    Only(Chosen),
}

impl Reach {
    /// These mail accounts alone, and no social account.
    pub fn mail(accounts: Vec<EmailAddress>) -> Self {
        Self::Only(Chosen {
            mail: accounts,
            social: Vec::new(),
        })
    }
}

/// The accounts an agent limited to some sees. Mail and social accounts
/// are given apart: a mail account does not give the social account of
/// the same address, nor the other way round.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "Kept")]
pub struct Chosen {
    pub mail: Vec<EmailAddress>,
    /// Social accounts, by their actors (`handle@domain`) as added.
    pub social: Vec<String>,
}

impl Chosen {
    /// Whether it holds no account at all.
    pub fn is_empty(&self) -> bool {
        self.mail.is_empty() && self.social.is_empty()
    }

    /// Whether it holds the social account of `actor`, in any spelling.
    pub fn has_social(&self, actor: &str) -> bool {
        self.social.iter().any(|a| a.eq_ignore_ascii_case(actor))
    }
}

/// A [`Chosen`] as the file may hold it: written before social accounts
/// could be given, a list of mail accounts.
#[derive(Deserialize)]
#[serde(untagged)]
enum Kept {
    Mail(Vec<EmailAddress>),
    Both {
        #[serde(default)]
        mail: Vec<EmailAddress>,
        #[serde(default)]
        social: Vec<String>,
    },
}

impl From<Kept> for Chosen {
    fn from(kept: Kept) -> Self {
        match kept {
            Kept::Mail(mail) => Self {
                mail,
                social: Vec::new(),
            },
            Kept::Both { mail, social } => Self { mail, social },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reach_written_before_social_accounts_reads_as_mail_alone() {
        let old: Reach = serde_json::from_str(r#"{"only":["work@example.org"]}"#).unwrap();
        let work = EmailAddress::parse("work@example.org").unwrap();
        assert_eq!(old, Reach::mail(vec![work.clone()]));

        let both = Reach::Only(Chosen {
            mail: vec![work],
            social: vec!["joe@forumall.app".into()],
        });
        let text = serde_json::to_string(&both).unwrap();
        assert_eq!(serde_json::from_str::<Reach>(&text).unwrap(), both);
        let every: Reach = serde_json::from_str(r#""every""#).unwrap();
        assert_eq!(every, Reach::Every);
    }

    #[test]
    fn a_social_account_is_held_in_any_spelling() {
        let chosen = Chosen {
            mail: Vec::new(),
            social: vec!["Joe@Forumall.app".into()],
        };
        assert!(chosen.has_social("joe@forumall.app"));
        assert!(!chosen.has_social("ada@forumall.app"));
        assert!(!chosen.is_empty());
        assert!(Chosen::default().is_empty());
    }
}
