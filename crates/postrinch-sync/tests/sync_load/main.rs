//! Sync under load, for measuring memory and speed (docs/memory.md,
//! "Sync"): one IMAP account synced from a server the person runs
//! (`tools/memory/sync-server.sh`, filled with synthetic mail by
//! `tools/memory/fill-mailbox.py`), through the code the window uses, into
//! a store that outlives the run, so a second run is an incremental sync
//! of the same store.
//!
//! It needs that server, so it is `#[ignore]`d and does nothing without
//! `POSTRINCH_LOAD_IMAPS`; `tools/memory/sample.py` runs it and samples
//! its memory and CPU. The account is stored as `add_account` stores one
//! after its check, without the check: Dovecot's test image has no working
//! submission service. Configuration, all from the
//! environment:
//!
//! - `POSTRINCH_LOAD_IMAPS`, `POSTRINCH_LOAD_SMTPS`: the servers'
//!   loopback addresses (`127.0.0.1:port`).
//! - `POSTRINCH_LOAD_CA`: the DER certificate of the CA that signed them.
//! - `POSTRINCH_LOAD_STORE`: the store's directory.
//! - `POSTRINCH_LOAD_USER`, `POSTRINCH_LOAD_PASSWORD`: the account.
//! - `POSTRINCH_LOAD_STEPS`: `sync`, `backfill` or both (the default,
//!   `sync,backfill`): a store left after `sync` alone is copied to
//!   measure many runs of `backfill` from the same start.
//!
//! The runtime is built as the window builds its sync runtime
//! (`sync_start.rs`): multi-threaded, one worker per core. Each phase's
//! wall time is printed, with the time of day for lining it up with
//! the sampler's samples, to standard error.

use std::sync::Arc;
use std::time::{Duration, Instant};

use postrinch_model::{
    Account, EmailAddress, FolderRoles, ImapSettings, Provider, Security, Server, SignInMethod,
};
use postrinch_store::Store;
use postrinch_sync::imap::{
    AccessTokens, Connector, ImapSecret, ImapSecrets, ImapSync, Timeouts, TlsConfig, TokenFuture,
};
use postrinch_sync::{MailSync, ProgressFn, SyncResult};
use postrinch_sync_core::MemorySecrets;
use rustls::pki_types::CertificateDer;

fn var(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("{name} is not set (see this file's docs)"))
}

fn mark(phase: &str, wall: Instant) {
    let epoch = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs_f64();
    eprintln!(
        "load: {phase} at={epoch:.2} wall={:.1}s",
        wall.elapsed().as_secs_f64()
    );
}

#[test]
#[ignore = "needs a filled IMAP server: see docs/memory.md, \"Measuring sync\""]
fn sync_an_imap_account_under_load() {
    if std::env::var_os("POSTRINCH_LOAD_IMAPS").is_none() {
        return;
    }
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(run());
}

async fn run() {
    let wall = Instant::now();
    let store = Store::open(var("POSTRINCH_LOAD_STORE")).unwrap();
    let ca = CertificateDer::from(std::fs::read(var("POSTRINCH_LOAD_CA")).unwrap());
    let user = var("POSTRINCH_LOAD_USER");
    let me = EmailAddress::parse(&user).unwrap();
    let secrets = ImapSecrets::new(Arc::new(MemorySecrets::default()));
    secrets
        .set(&me, &ImapSecret::password(var("POSTRINCH_LOAD_PASSWORD")))
        .await
        .unwrap();
    let connector =
        Connector::new(TlsConfig::with_extra_roots(vec![ca]).unwrap()).with_timeouts(Timeouts {
            connect: Duration::from_secs(10),
            command: Duration::from_secs(300),
        });
    let imap = ImapSync::new(store.clone(), connector, secrets.clone(), Arc::new(NoOAuth));
    let mail = MailSync::new(store.clone(), None, imap.clone());
    mark("opened", wall);

    if store.account(&me).unwrap().is_none() {
        let server = |name: &str| {
            let addr: std::net::SocketAddr = var(name).parse().unwrap();
            Server {
                host: addr.ip().to_string(),
                port: addr.port(),
                security: Security::Tls,
                username: user.clone(),
            }
        };
        let settings = ImapSettings {
            imap: server("POSTRINCH_LOAD_IMAPS"),
            smtp: server("POSTRINCH_LOAD_SMTPS"),
            sign_in: SignInMethod::Password,
            roles: FolderRoles::default(),
            server_files_sent: false,
            server_files_sent_chosen: true,
        };
        // Stored as `ImapSync::add_account` stores it after checking both
        // servers: the check is not what is measured, and a test server
        // need not relay mail for SMTP to pass it.
        store
            .change_account(&me, |_| {
                let mut account = Account::new(me.clone(), Provider::Imap);
                account.display_name = Some("Load".into());
                account.imap = Some(settings);
                account.signed_in();
                account
            })
            .unwrap();
        mark("added", wall);
    }

    let steps = std::env::var("POSTRINCH_LOAD_STEPS").unwrap_or("sync,backfill".into());
    let quiet: ProgressFn = Arc::new(|_| {});
    if steps.split(',').any(|s| s == "sync") {
        sync(&mail, &me, &quiet, wall).await;
    }
    if steps.split(',').any(|s| s == "backfill") {
        let filled = mail.backfill(&me, quiet).await.unwrap();
        mark(&format!("backfilled fetched={}", filled.fetched), wall);
    }
}

async fn sync(mail: &MailSync, me: &EmailAddress, quiet: &ProgressFn, wall: Instant) {
    let synced = mail.sync(me, quiet.clone()).await.unwrap();
    mark(
        &format!(
            "synced full={} headers={} fetched={}",
            synced.full, synced.headers, synced.fetched
        ),
        wall,
    );
}

/// A password account asks for no access token; one asked for is a bug.
struct NoOAuth;

impl AccessTokens for NoOAuth {
    fn access_token<'a>(
        &'a self,
        account: &'a EmailAddress,
    ) -> TokenFuture<'a, SyncResult<String>> {
        panic!("a password account asked for {account}'s access token")
    }

    fn invalidate<'a>(&'a self, _: &'a EmailAddress) -> TokenFuture<'a, ()> {
        Box::pin(async {})
    }
}
