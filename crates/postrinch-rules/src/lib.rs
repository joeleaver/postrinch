//! Mail rules: one ordered set per account, each rule run by the mail
//! server where the server matches exactly the same mail, in Postrinch
//! where it cannot, and split between the two when it has to be.
//!
//! docs/rules.md is the contract. This crate is the part with no I/O:
//! what a rule says ([`Rule`]), whether a message matches it here
//! ([`matching`]), and what Gmail should run for a rule set
//! ([`gmail::compile`]). Sync creates the filters and the local runner acts
//! on what the compiler leaves to it.

mod category;
mod edit;
pub mod gmail;
pub mod guard;
pub mod matching;
mod record;
mod rule;
mod shown;
mod summary;
pub mod visible;
mod words;

pub use category::Category;
pub use edit::RuleEdit;
pub use record::{Elsewhere, Local, Made, Proposed, Running, Settings};
pub use rule::{
    Action, Condition, MARKER_PREFIX, Match, Rule, RuleError, RuleSet, Test, When,
    is_reserved_label,
};
pub use summary::summarize;
pub use words::words;
