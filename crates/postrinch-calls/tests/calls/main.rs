//! A call's media between real rinch-rtc peers on loopback, its signals
//! carried by the fake provider (`postrinch-ofscp-fake`) and the social
//! engine, as between real clients.

mod harness;
mod host;
mod mesh;
mod mic_lost;
mod own_mic;
mod playback;
mod relayed;
mod resume;
mod room;
mod sfu;
mod sound;
mod state;
