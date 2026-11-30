//! A fake provider as a process of its own, to try the window against
//! (docs/ofscp.md, "Testing"): `cargo run -p postrinch-ofscp-fake
//! --example serve -- <dir>`.
//!
//! It serves `https://127.0.0.1:PORT` with Ada (`ada@127.0.0.1:PORT`) and
//! Bob, both with the password below, and a group of Bob's that Ada is in.
//! Into `<dir>` it writes `root.pem`, the certificate it serves, and
//! prints Ada's actor. The window trusts it when `SSL_CERT_FILE` names a
//! bundle of the system's roots and that one. It runs until killed.

use std::path::PathBuf;

use postrinch_ofscp_fake::{FakeProvider, root_certificate_pem};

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
    std::future::pending::<()>().await;
    Ok(())
}
