//! A fake provider as a process of its own, to try the window against
//! (docs/ofscp.md, "Testing"): `cargo run -p postrinch-ofscp-fake
//! --example serve -- <dir>`.
//!
//! It serves `https://127.0.0.1:PORT` with Ada (`ada@127.0.0.1:PORT`) and
//! Bob, both with the password below, and a group of Bob's that Ada is in.
//! To try joining there are also a group Ada is the admin of, with requests
//! and invites, and, on a second provider, groups she follows a channel of
//! (one open, one to ask, one by invite) and invites to a fourth.
//! Into `<dir>` it writes `root.pem`, the certificate it serves, and
//! prints Ada's actor and the invites' links. The window trusts it when `SSL_CERT_FILE` names a
//! bundle of the system's roots and that one. It runs until killed.
//!
//! It reads one command a line:
//!
//! - `post <text>`: Bob posts it in the group
//! - `dm <text>`: Bob sends it to Ada privately
//! - `zoe <text>`: so does Zoe, of the second provider
//! - `presence <online|away|dnd|offline>`: Bob's is told to be that
//! - `skew <seconds>`: the provider's clock is that far from this one's
//! - `refuse on|off`: it refuses every signature, and drops its sockets
//! - `fail <n>`: it answers the next `n` requests with a failure
//! - `call <bob|ines|tomas>`: they start the call in Rust Audio's call
//!   channel standup, or join the one going there
//! - `hangup <bob|ines|tomas>`: they leave it; the last to leave ends it
//! - `camera <bob|ines|tomas> on|off`: in the call, their camera goes on
//!   or off (they send no picture)
//! - `drop`: Ada's connection to the call drops, as her network failing
//!   would, and every sign-in is refused until `back`: her line stays down
//! - `back`: sign-ins are taken again, so her line can come back
//! - `end`: the call in standup ends, as its host ends it
//!
//! It hosts calls, as a mesh (§9.4), with direct calls. Ada is the admin
//! of Rust Audio, so may mute, deafen, remove, move to its other call
//! channel, jam, and end a call there. The others in a call are bound to
//! no connection: they are listed, but send no sound.

use std::path::PathBuf;

use ofscp_core::wire::{Availability, JoinPolicy, RoleDefinition, Tier};
use ofscp_core::{Actor, LocalId};
use postrinch_ofscp_fake::{CallHosting, FakeProvider, root_certificate_pem};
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
    provider.name_user(&ada, "Ada Lovelace");
    provider.name_user(&bob, "Bob Tanaka");
    let group = provider.create_group(&bob, "Bob's group");
    let channel = provider.create_channel(&group, "general");
    provider.add_member(&group, &ada, "member");
    provider.post_as(&bob, &group, &channel, "Welcome, Ada.");
    let (audio, standup) = administered(&provider, &ada, &bob);
    provider.host_calls(CallHosting {
        ice_servers: Vec::new(),
        ..CallHosting::mesh()
    });
    let callers = ["bob", "ines", "tomas"].map(|h| provider.actor(h));
    let mut in_call: Vec<Actor> = Vec::new();
    let other = FakeProvider::start().await?;
    let zoe = other.add_user("zoe", PASSWORD);
    other.name_user(&zoe, "Zoë Marsh");
    let links = elsewhere(&other, &provider, &ada);
    std::fs::create_dir_all(&dir)?;
    std::fs::write(dir.join("root.pem"), root_certificate_pem())?;
    println!("{ada}");
    for link in links {
        println!("{link}");
    }
    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    while let Some(line) = lines.next_line().await? {
        let (command, rest) = line.split_once(' ').unwrap_or((&line, ""));
        let faults = provider.faults();
        match (command, rest.parse::<i64>().ok()) {
            ("post", _) => {
                provider.post_as(&bob, &group, &channel, rest);
            }
            ("dm", _) => {
                provider.send_private(&bob, &ada, rest);
            }
            ("zoe", _) => {
                provider.send_private(&zoe, &ada, rest);
            }
            ("presence", _) => provider.tell_presence(
                &bob,
                match rest {
                    "online" => Availability::Online,
                    "away" => Availability::Away,
                    "dnd" => Availability::Dnd,
                    _ => Availability::Offline,
                },
            ),
            ("skew", Some(seconds)) => faults.set_clock_offset(seconds),
            ("refuse", _) => {
                faults.refuse_signatures(rest == "on");
                faults.drop_sockets();
            }
            ("fail", Some(n)) => faults.fail_next(u32::try_from(n).unwrap_or(0), None),
            ("call" | "hangup", _) => {
                let Some(who) = callers.iter().find(|a| a.handle() == rest) else {
                    eprintln!("nobody called {rest}");
                    continue;
                };
                let going = provider.call_going(&standup);
                match (command, in_call.contains(who)) {
                    ("call", false) if going => provider.join_call(who, &audio, &standup),
                    ("call", false) => provider.start_call(who, &audio, &standup),
                    ("hangup", true) => provider.leave_call(who, &audio, &standup),
                    _ => {
                        eprintln!(
                            "{rest} is {} the call",
                            if command == "call" { "in" } else { "not in" }
                        );
                        continue;
                    }
                }
                in_call.retain(|a| a != who);
                if command == "call" {
                    in_call.push(who.clone());
                }
            }
            ("camera", _) => {
                let (handle, on) = rest.split_once(' ').unwrap_or((rest, ""));
                match callers.iter().find(|a| a.handle() == handle) {
                    Some(who) if in_call.contains(who) && matches!(on, "on" | "off") => {
                        provider.set_seeded_camera(who, &audio, &standup, on == "on");
                    }
                    Some(_) => eprintln!("usage: camera <someone in the call> on|off"),
                    None => eprintln!("nobody called {handle}"),
                }
            }
            ("drop", _) => match provider.session_in_call(&ada, &audio, &standup) {
                Some(session) => {
                    faults.refuse_ws_auth(true);
                    if !provider.close_call_connection(&session, 1001) {
                        eprintln!("Ada's session is bound to no connection");
                    }
                }
                None => eprintln!("Ada is not in the call"),
            },
            ("back", _) => faults.refuse_ws_auth(false),
            ("end", _) if provider.call_going(&standup) => {
                provider.end_call(&audio, &standup);
                in_call.clear();
            }
            ("end", _) => eprintln!("no call is going"),
            _ => eprintln!("not a command: {line}"),
        }
    }
    // No more input: it still serves.
    std::future::pending::<()>().await;
    Ok(())
}

/// A group on `provider` Ada is the admin of, people asking to join it and
/// an invite to it, with two call channels. The answer is the group and
/// its call channel standup.
fn administered(provider: &FakeProvider, ada: &Actor, bob: &Actor) -> (LocalId, LocalId) {
    let group = provider.create_group(bob, "Rust Audio");
    let general = provider.create_channel(&group, "general");
    let standup = provider.create_call_channel(&group, "standup");
    provider.create_call_channel(&group, "jam");
    provider.add_member(&group, ada, "admin");
    provider.configure_group(&group, |g| {
        g.join_policy = JoinPolicy::Request;
        g.permissions.moderate = Some(vec!["admin".into(), "moderator".into()]);
        g.roles = Some(vec![RoleDefinition {
            name: "moderator".into(),
            label: Some("Moderator".into()),
            color: None,
        }]);
    });
    for (handle, message) in [
        (
            "ines",
            Some("I build granular synths, a colleague sent me."),
        ),
        ("tomas", None),
    ] {
        let asks = provider.add_user(handle, PASSWORD);
        provider.ask_to_join(&group, &asks, message);
    }
    provider.add_invite(bob, &group, Some(&general), Some(10));
    (group, standup)
}

/// Groups on `other`, for Ada of `home` to join. The answer is links to
/// one she knows nothing of: one that works, and one used up.
fn elsewhere(other: &FakeProvider, home: &FakeProvider, ada: &Actor) -> [String; 2] {
    let mira = other.add_user("mira", PASSWORD);
    let open_to_read = |name: &str, policy: JoinPolicy| -> (LocalId, LocalId) {
        let group = other.create_group(&mira, name);
        other.configure_group(&group, |g| {
            g.tier = Tier::Public;
            g.join_policy = policy;
        });
        let channel = other.create_channel(&group, "news");
        other.configure_channel(&channel, |c| c.tier = Tier::Public);
        other.post_as(&mira, &group, &channel, "Welcome.");
        let uri = format!(
            "{}/api/groups/{}/channels/{}",
            other.base_url(),
            group.as_str(),
            channel.as_str()
        );
        home.follow(ada, &uri);
        (group, channel)
    };
    open_to_read("Field Recordings", JoinPolicy::Open);
    open_to_read("Tape Loops", JoinPolicy::Request);
    open_to_read("Studio Notes", JoinPolicy::Invite);
    let synths = other.create_group(&mira, "Synth Makers");
    let blog = other.create_channel(&synths, "blog");
    other.create_channel(&synths, "patches");
    other.post_as(&mira, &synths, &blog, "A first post.");
    [
        other.add_invite(&mira, &synths, Some(&blog), None),
        other.add_invite(&mira, &synths, None, Some(0)),
    ]
}
