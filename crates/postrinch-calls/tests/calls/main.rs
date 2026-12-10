//! A call's media between real rinch-rtc peers on loopback, its signals
//! carried by the fake provider (`postrinch-ofscp-fake`) and the social
//! engine, as between real clients.

mod harness;
mod host;
mod mesh;
mod resume;
mod room;
mod sfu;
mod state;
