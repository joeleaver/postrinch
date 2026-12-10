//! The social engine against `postrinch-ofscp-fake`: real HTTPS on
//! 127.0.0.1, device keys in memory, the store in a temporary folder.

mod accounts;
mod calls;
mod common;
mod errors;
mod history;
mod joining;
mod live;
mod media;
mod optional_reads;
mod outbox;
mod removal;
mod said;
mod sync;
mod unreadable;
mod waiting;
