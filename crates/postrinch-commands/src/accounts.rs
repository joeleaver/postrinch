//! The accounts, as Settings shows them.

use postrinch_model::Account;
use serde::{Deserialize, Serialize};

use crate::{CommandResult, Commands};

/// An account and how much of its mail is on this computer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountInfo {
    pub account: Account,
    /// Messages stored, whole or by their headers alone.
    pub messages: usize,
    /// Of those, the ones whose bodies are downloaded.
    pub downloaded: usize,
}

impl Commands {
    /// Every account, in the order they were added.
    pub fn accounts(&self) -> CommandResult<Vec<AccountInfo>> {
        let mut infos = Vec::new();
        for account in self.visible_accounts()? {
            // Only the messages written whole: one still being written is
            // not there yet.
            let counts = self.store.message_counts(&account.address)?;
            infos.push(AccountInfo {
                account,
                messages: counts.messages,
                downloaded: counts.downloaded,
            });
        }
        Ok(infos)
    }
}

#[cfg(test)]
mod tests {
    use postrinch_model::{
        Account, EmailAddress, Flags, Label, LabelKind, Message, MessageHeaders, Provider,
        ProviderMessageId, ProviderThreadId, SystemLabel, Timestamp,
    };
    use postrinch_store::Store;

    use super::*;

    fn message(me: &EmailAddress, id: &str) -> Message {
        Message {
            account: me.clone(),
            id: ProviderMessageId(id.into()),
            thread: ProviderThreadId(id.into()),
            headers: MessageHeaders::default(),
            received: Timestamp::from_millis(1_000),
            labels: vec!["INBOX".into()],
            flags: Flags::default(),
            snippet: String::new(),
            body_text: String::new(),
            attachments: Vec::new(),
            size: 0,
            downloaded: true,
        }
    }

    /// A message whose writing stopped half way is not yet mail on this
    /// computer: Settings does not count it.
    #[test]
    fn a_message_not_written_yet_is_not_counted() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let me = EmailAddress::parse("me@example.org").unwrap();
        store
            .put_account(&Account::new(me.clone(), Provider::Google))
            .unwrap();
        let inbox = Label::new("INBOX", "Inbox", LabelKind::System(SystemLabel::Inbox));
        store.put_label(&me, &inbox).unwrap();
        store.put_message(&message(&me, "m1"), None).unwrap();
        store.fail_creates("MessageContent", 1);
        assert!(store.put_message(&message(&me, "m2"), None).is_err());

        let infos = Commands::new(store).accounts().unwrap();
        assert_eq!((infos[0].messages, infos[0].downloaded), (1, 1));
    }
}
