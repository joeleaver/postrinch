//! A fake provider as a process of its own, to try the window against
//! (docs/ofscp.md, "Testing"): `cargo run -p postrinch-ofscp-fake
//! --example serve -- <dir>`.
//!
//! It serves `https://127.0.0.1:PORT` with Ada (`ada@127.0.0.1:PORT`) and
//! Bob, both with the password below, and a group of Bob's that Ada is in.
//! Into `<dir>` it writes `root.pem`, the certificate it serves, and
//! prints Ada's actor. The window trusts it when `SSL_CERT_FILE` names a
//! bundle of the system's roots and that one. It runs until killed.
//!
//! It reads one command a line:
//!
//! - `post <text>`: Bob posts it in the group
//! - `skew <seconds>`: the provider's clock is that far from this one's
//! - `refuse on|off`: it refuses every signature, and drops its sockets
//! - `fail <n>`: it answers the next `n` requests with a failure

use std::path::PathBuf;

use postrinch_ofscp_fake::{FakeProvider, root_certificate_pem};
use tokio::io::{AsyncBufReadExt, BufReader};

/// Ada's and Bob's password.
const PASSWORD: &str = "a-test-password-0123";

#[tokio::main]
async fn main() -> std::io::Result<()> {
    let dir: PathBuf = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .ok_or_else(|| std::io::Error::other("usage: serve <dir for root.pem>"))?;
    let provider = FakeProvider::start().await?;
    let ada = provider.add_user("ada", PASSWORD);
    let bob = provider.add_user("bob", PASSWORD);
    let group = provider.create_group(&bob, "Bob's group");
    let channel = provider.create_channel(&group, "general");
    provider.add_member(&group, &ada, "member");
    provider.post_as(&bob, &group, &channel, "Welcome, Ada.");
    std::fs::create_dir_all(&dir)?;
    std::fs::write(dir.join("root.pem"), root_certificate_pem())?;
    println!("{ada}");
    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    while let Some(line) = lines.next_line().await? {
        let (command, rest) = line.split_once(' ').unwrap_or((&line, ""));
        let faults = provider.faults();
        match (command, rest.parse::<i64>().ok()) {
            ("post", _) => {
                provider.post_as(&bob, &group, &channel, rest);
            }
            ("skew", Some(seconds)) => faults.set_clock_offset(seconds),
            ("refuse", _) => {
                faults.refuse_signatures(rest == "on");
                faults.drop_sockets();
            }
            ("fail", Some(n)) => faults.fail_next(u32::try_from(n).unwrap_or(0), None),
            _ => eprintln!("not a command: {line}"),
        }
    }
    // No more input: it still serves.
    std::future::pending::<()>().await;
    Ok(())
}
