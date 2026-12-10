//! What can go wrong with a social account.

use postrinch_ofscp::ofscp_core::IdentError;
use postrinch_store::{SocialAccountState, StoreError};
use postrinch_sync_core::KeychainError;

/// A result of the social engine.
pub type SocialResult<T, E = SocialError> = std::result::Result<T, E>;

/// Why a social account could not be added, signed in, synced or removed.
#[derive(Debug, thiserror::Error)]
pub enum SocialError {
    /// What the person typed is not an actor (`handle@domain`, §2.2).
    #[error("{input:?} is not an OFSCP address (handle@domain): {source}")]
    NotAnActor {
        input: String,
        #[source]
        source: IdentError,
    },
    /// A private conversation was asked for with the account itself.
    #[error("{0} cannot start a conversation with itself")]
    WithYourself(String),
    /// Nobody has this address at its provider (§7.4: a private message
    /// goes to its recipient's home).
    #[error("there is no {0}")]
    NoSuchPerson(String),
    /// The account is already on this computer.
    #[error("{0} is already added")]
    AlreadyAdded(String),
    /// No such account on this computer.
    #[error("no account {0}")]
    NoAccount(String),
    /// The account keeps no such place: it was left meanwhile, perhaps.
    #[error("{actor} has no place {place}")]
    NoPlace { actor: String, place: String },
    /// The account has no such draft.
    #[error("{actor} has no draft {draft}")]
    NoDraft { actor: String, draft: String },
    /// The draft does not carry the file asked about: save it with the
    /// file first.
    #[error("draft {draft} does not carry {file:?}")]
    NotOnDraft { draft: String, file: String },
    /// The provider refused the handle and password (§4.1.2).
    #[error("{actor}: the handle or password is wrong")]
    WrongPassword { actor: String },
    /// The account cannot talk to its provider until the person acts:
    /// signs in again, or sets this computer's clock.
    #[error("{actor} {}", unusable(*.state))]
    Unusable {
        actor: String,
        state: SocialAccountState,
    },
    /// The home provider answered `404` to a read every provider must offer
    /// its accounts (§12): it does not follow the spec, and nothing can be
    /// told from the answer about what the account has there.
    #[error("{domain} doesn't offer {what}, which Postrinch needs")]
    NotOffered {
        domain: String,
        /// What is missing, as it reads in a sentence.
        what: &'static str,
    },
    /// A provider refused or failed a request.
    #[error(transparent)]
    Transport(#[from] postrinch_ofscp::Error),
    /// A command on a provider's socket got no answer, or was refused.
    #[error("on the socket: {0}")]
    Socket(#[from] postrinch_ofscp::ws::RequestError),
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Keychain(#[from] KeychainError),
    /// What the keychain holds for an account does not read as a device
    /// key.
    #[error("the device key kept for {actor} is damaged: {reason}")]
    DamagedKey { actor: String, reason: String },
    /// Media larger than the whole media cache: it is not fetched.
    #[error("{url} is {size} bytes, more than the media cache's {limit}")]
    MediaTooLarge { url: String, size: u64, limit: u64 },
    /// Fetched media whose bytes do not match the hash it claims: it is
    /// not kept.
    #[error("{url} does not match its hash")]
    MediaDamaged { url: String },
    /// What the person gave is not an invite link (§5.6).
    #[error("{0:?} is not an invite link (https://provider/invite/…)")]
    NotAnInviteLink(String),
    /// The provider knows no such invite, or it has expired (§5.6 `404`).
    #[error("this invite is not valid: it may have expired or been revoked")]
    InviteNotValid,
    /// Every use of the invite is spent (§5.6 `409`).
    #[error("this invite has been used up")]
    InviteUsedUp,
    /// The group takes members only by invite (§5.7 `403`).
    #[error("{group} takes members by invite only")]
    InviteOnly { group: String },
    /// The group's provider will not let the person join, for a reason
    /// other than its taking members by invite only, or one that cannot be
    /// told from here because the group may not be read (§5.7 `403`).
    #[error("{group} does not let you join{}", detail.as_ref().map(|d| format!(": {d}")).unwrap_or_default())]
    JoinRefused {
        group: String,
        /// The provider's own words, if it gave any.
        detail: Option<String>,
    },
    /// The person owns the group, and its provider will not let its owner
    /// leave until ownership is handed on (§5.7 `409`). Nothing changed.
    #[error("{group}: its owner may not leave{}", detail.as_ref().map(|d| format!(": {d}")).unwrap_or_default())]
    OwnerCannotLeave {
        group: String,
        /// The provider holding the group, as a domain.
        provider: String,
        /// The provider's own words, if it gave any.
        detail: Option<String>,
    },
    /// The person left the group, but home would not stop listing it, so
    /// it is kept here: leaving again finishes it.
    #[error("left {group}, but {home} still lists it: {source}")]
    LeftButListed {
        group: String,
        /// The person's home provider, as a domain.
        home: String,
        source: Box<SocialError>,
    },
    /// The person left the group, but what is kept of it here could not be
    /// forgotten: as home no longer lists it, the next sync forgets it.
    #[error("left {group}, but it could not be forgotten here: {source}")]
    LeftButKept {
        group: String,
        source: Box<SocialError>,
    },
    /// Not the URI of a group (§2.2 `https://{provider}/api/groups/{id}`).
    #[error("{0:?} is not a group")]
    NotAGroup(String),
    /// Not the URI of a channel (§2.2), or not of one in the group meant.
    #[error("{0:?} is not a channel")]
    NotAChannel(String),
    /// An invite or request id that is not one (§2.2 local ids).
    #[error("{0:?} is not an id")]
    NotAnId(String),
    /// A time, in milliseconds since the epoch, out of range.
    #[error("{0} is not a time")]
    NotATime(i64),
    /// A provider's pages of a place have no end to walk to (§7.2): it
    /// gave a cursor it had given before, so they go round in a circle, or
    /// they went on past more pages than any history fills.
    /// Neither says where the place's history ends, so nothing is taken
    /// for its end.
    #[error("{provider}'s pages of {place} have no end: {why}")]
    EndlessPages {
        provider: String,
        place: String,
        why: String,
    },
    /// The provider that would host a place's calls hosts none, or no
    /// direct calls for a private conversation (§9.1 `capabilities.calls`).
    #[error("{provider} hosts no {}calls", if *direct { "direct " } else { "" })]
    NoCalls { provider: String, direct: bool },
    /// The call's host could not be reached, or refused the socket a
    /// call is joined on (§9.1).
    #[error("the call's connection to {provider} failed: {source}")]
    CallConnect {
        provider: String,
        #[source]
        source: Box<postrinch_ofscp::ws::ConnectError>,
    },
    /// The participation is over: nothing more can be done in the call.
    #[error("the call is over")]
    CallOver,
    /// The call's connection dropped and is coming back (§9.3): try again
    /// once it has.
    #[error("the call is reconnecting")]
    CallReconnecting,
    /// A blocking task (the keychain, the store) did not finish.
    #[error("a background task failed: {0}")]
    Task(String),
}

impl SocialError {
    /// Whether trying the same again may work: a provider could not be
    /// reached or failed for now, or this computer did. Not when it
    /// refused what was asked, when the person must see to the account
    /// first, or when what was named is not there.
    pub fn worth_retrying(&self) -> bool {
        match self {
            Self::Transport(error) => !crate::outbox::outcome::is_refusal(error),
            Self::LeftButListed { source, .. } => source.worth_retrying(),
            Self::Socket(_)
            | Self::Store(_)
            | Self::Keychain(_)
            | Self::Task(_)
            | Self::CallReconnecting => true,
            Self::CallConnect { source, .. } => !matches!(
                **source,
                postrinch_ofscp::ws::ConnectError::Refused { error: Some(_), .. }
            ),
            _ => false,
        }
    }
}

/// How an account that cannot be used reads.
fn unusable(state: SocialAccountState) -> &'static str {
    match state {
        SocialAccountState::NeedsSignIn => "must sign in again",
        SocialAccountState::ClockSkewed => {
            "cannot sign requests: this computer's clock is too far from its provider's; set the clock right"
        }
        SocialAccountState::Active => "is signed in",
    }
}

impl From<tokio::task::JoinError> for SocialError {
    fn from(e: tokio::task::JoinError) -> Self {
        Self::Task(e.to_string())
    }
}
