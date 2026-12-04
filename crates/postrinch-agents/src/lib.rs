//! Agents: the apps the person lets read and change their mail, through
//! `postrinch-mcp`.
//!
//! Each agent has a name, a key (shown once, kept here only as its SHA-256)
//! and the accounts it may see ([`registry`]). An app launches
//! `postrinch-mcp` with the key in `POSTRINCH_AGENT_KEY`; the bridge
//! connects to the running app over loopback ([`client`]), and the app checks
//! the key and answers each call through the command layer limited to the
//! agent's accounts ([`serve`]). The agents file is read again on every
//! call, so removing an agent or narrowing it takes effect at once.

mod calendar;
mod calendar_share;
mod calendar_write;
mod change;
pub mod claude_code;
pub mod client;
pub mod connect;
mod invitations;
mod later;
mod reach;
pub mod registry;
mod remote;
pub mod rule_shape;
pub mod serve;
pub mod setup;
mod setup_file;
mod social;
mod social_shape;
pub mod social_view_shape;
pub mod social_wire;
mod social_write;
pub mod view_shape;
mod views;
mod views_rules;
mod views_saved;
pub mod wire;

pub use reach::{Chosen, Reach};
pub use registry::{Agent, Agents, Setup};
pub use remote::Remote;
pub use setup::App;
pub use social_wire::SocialCall;
pub use wire::{Call, Changed, KEY_ENV, ProposedFile};
