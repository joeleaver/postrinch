//! What an action changed, message by message, so that it can be taken
//! back exactly: undoing marking twelve conversations read, three of which
//! were read already, leaves those three read.

use postrinch_model::{EmailAddress, MessageChange, ProviderMessageId};

use crate::{CommandResult, Commands};

/// The changes an action made, in the order made: each account's
/// messages and what was changed about them. Only messages the change
/// really changed are named (see [`Commands::act`]), so each change's
/// [inverse](MessageChange::inverse) takes it back.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Made {
    changes: Vec<(EmailAddress, Vec<ProviderMessageId>, MessageChange)>,
}

impl Made {
    /// Whether it changed nothing.
    pub fn is_empty(&self) -> bool {
        self.changes.is_empty()
    }

    /// How many messages it changed, counting a message once per change.
    pub fn messages(&self) -> usize {
        self.changes.iter().map(|(_, ids, _)| ids.len()).sum()
    }

    /// Add what a later change made.
    pub fn extend(&mut self, later: Made) {
        self.changes.extend(later.changes);
    }

    pub(crate) fn push(
        &mut self,
        account: EmailAddress,
        ids: Vec<ProviderMessageId>,
        change: MessageChange,
    ) {
        self.changes.push((account, ids, change));
    }
}

impl Commands {
    /// Take back what `made` changed, the latest change first. Like any
    /// change it shows at once and goes to the provider through the
    /// outbox. A message changed again since is changed back all the
    /// same: undo takes back this action, whatever came after.
    pub fn undo(&self, made: &Made) -> CommandResult<()> {
        for (account, _, _) in &made.changes {
            self.check(account)?;
        }
        for (account, ids, change) in made.changes.iter().rev() {
            self.store
                .change_messages(account, ids, &change.inverse())?;
        }
        Ok(())
    }
}
