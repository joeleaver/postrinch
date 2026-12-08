//! Tests of the fake provider itself, in one binary so the shared helpers
//! in `common` are compiled once.

mod auth;
mod calls;
mod common;
mod federation;
mod invites;
mod media;
mod raw;
mod rest;
mod signing;
mod targets;
mod ws;
