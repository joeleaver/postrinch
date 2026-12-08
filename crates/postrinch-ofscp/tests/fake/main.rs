//! The transport against `postrinch-ofscp-fake`: real HTTPS and WSS on
//! 127.0.0.1, with the fake's faults switched on and off.

mod busy;
mod common;
mod denied;
mod federation;
mod http;
mod media;
mod secrets;
mod targets;
mod v31;
mod ws;
