//! What an action's notices are about: the object it acted on, and the
//! things that object goes with (notice_board.rs).

use postrinch_model::{EmailAddress, ProviderThreadId};
use postrinch_store::{PlaceRef, SocialMessage};

/// Something a notice can be about that can be gone: removed, or left for
/// something else on screen. An error about it goes then, as nothing the
/// person does can succeed on it any more. notice_gone.rs watches for it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Thing {
    /// A mail account, by its key.
    Account(String),
    /// A social account, by its actor in lower case.
    SocialAccount(String),
    /// A channel or conversation of a social account.
    Place(String),
    /// A message in a channel or conversation, by its id there, while it
    /// shows: sent under its provider's id, deleted, or left for another
    /// stream, it is gone.
    SocialMessage(String),
    /// A group a social account is in.
    Group(String),
    /// A group a social account knows, and is not in and has not asked to
    /// join.
    Unjoined(String),
    /// A request to join a group, waiting for an answer.
    JoinRequest(String),
    /// An invite to a group, by its id: never by its link.
    Invite(String),
    /// One of the person's views of mail.
    View(String),
    /// One of Social's views.
    SocialView(String),
    Agent(String),
    Event(String),
    /// The list on screen, by its view.
    List(String),
    /// Social's stream on screen, by its view and tab.
    Stream(String),
    /// The conversation on screen.
    Thread(String),
    /// The search on screen, by its words.
    Search(String),
}

impl Thing {
    pub fn account(account: &EmailAddress) -> Self {
        Self::Account(account.key())
    }

    pub fn social_account(actor: &str) -> Self {
        Self::SocialAccount(actor.to_ascii_lowercase())
    }

    pub fn place(actor: &str, id: &str) -> Self {
        Self::Place(of_account(actor, id))
    }

    pub fn group(actor: &str, uri: &str) -> Self {
        Self::Group(of_account(actor, uri))
    }

    pub fn social_message(message: &SocialMessage) -> Self {
        let place = of_account(&message.account, &message.place);
        Self::SocialMessage(format!("{place} {}", message.id))
    }

    pub fn unjoined(actor: &str, uri: &str) -> Self {
        Self::Unjoined(of_account(actor, uri))
    }

    pub fn join_request(actor: &str, uri: &str, id: &str) -> Self {
        Self::JoinRequest(format!("{} {id}", of_account(actor, uri)))
    }

    pub fn invite(actor: &str, uri: &str, id: &str) -> Self {
        Self::Invite(format!("{} {id}", of_account(actor, uri)))
    }

    pub fn stream(view: &str, tab: Option<&PlaceRef>) -> Self {
        Self::Stream(match tab {
            Some(tab) => format!("{view} {} {}", tab.account, tab.id),
            None => view.to_owned(),
        })
    }

    pub fn thread(account: &EmailAddress, thread: &ProviderThreadId) -> Self {
        Self::Thread(format!("{} {}", account.key(), thread.0))
    }
}

/// A name for what `id` names to a social account.
fn of_account(actor: &str, id: &str) -> String {
    format!("{} {id}", actor.to_ascii_lowercase())
}

/// One thing an action acts on, by a name of its own among the action's
/// objects, and what it goes with.
#[derive(Debug, Clone)]
pub struct Object {
    pub(crate) name: String,
    pub(crate) of: Vec<Thing>,
}

impl Object {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            of: Vec::new(),
        }
    }

    /// A mail account.
    pub fn account(account: &EmailAddress) -> Self {
        Self::new(account.key()).of(Thing::account(account))
    }

    /// A social account.
    pub fn social_account(actor: &str) -> Self {
        Self::new(actor.to_ascii_lowercase()).of(Thing::social_account(actor))
    }

    /// A channel or conversation of a social account.
    pub fn place(actor: &str, id: &str) -> Self {
        Self::new(of_account(actor, id))
            .of(Thing::social_account(actor))
            .of(Thing::place(actor, id))
    }

    /// A group, as a social account knows it.
    pub fn group(actor: &str, uri: &str) -> Self {
        Self::new(of_account(actor, uri)).of(Thing::social_account(actor))
    }

    /// A message in a channel or conversation: what fails on it is told
    /// while it shows (notice_gone.rs).
    pub fn social_message(message: &SocialMessage) -> Self {
        let mut object = Self::place(&message.account, &message.place);
        object.name = format!("{} {}", object.name, message.id);
        object.of(Thing::social_message(message))
    }

    /// One part of the object, by its name there: a reaction of a message.
    pub fn part(mut self, name: &str) -> Self {
        self.name = format!("{} {name}", self.name);
        self
    }

    /// Errors about the object go once `thing` is gone.
    pub fn of(mut self, thing: Thing) -> Self {
        self.of.push(thing);
        self
    }
}

impl From<&str> for Object {
    fn from(name: &str) -> Self {
        Self::new(name)
    }
}

impl From<String> for Object {
    fn from(name: String) -> Self {
        Self::new(name)
    }
}
