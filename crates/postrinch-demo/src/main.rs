//! `postrinch-demo [--bulk N [--pictures-base URL] [--pictures-dir DIR]]
//! <store folder>`: write the demo store into a new or empty folder. Point
//! the window at it with `XDG_DATA_HOME` set to the folder's parent, so the
//! store is `$XDG_DATA_HOME/postrinch` (tools/demo-window.sh does it all).
//!
//! `--bulk N` adds N made-up conversations, for measuring the window at a
//! real mailbox's volume (see `bulk.rs`): newsletters' pictures from the
//! web point at `--pictures-base`, and with `--pictures-dir` are written
//! there for a local web server to serve.

use std::path::PathBuf;
use std::process::ExitCode;

use postrinch_demo::{Bulk, BulkGenerator};

const USAGE: &str = "usage: postrinch-demo [--bulk N [--pictures-base URL] [--pictures-dir DIR]] <store folder>   (a new or empty folder)";

struct Args {
    root: PathBuf,
    bulk: Option<Bulk>,
}

fn parse(mut args: impl Iterator<Item = std::ffi::OsString>) -> Result<Args, String> {
    let mut root = None;
    let mut bulk: Option<Bulk> = None;
    let mut base = None;
    let mut dir = None;
    while let Some(arg) = args.next() {
        let mut value = |name: &str| args.next().ok_or_else(|| format!("{name} needs a value"));
        match arg.to_str() {
            Some("--bulk") => {
                let n = value("--bulk")?;
                let n = n
                    .to_str()
                    .and_then(|n| n.parse().ok())
                    .ok_or("--bulk takes a number of conversations")?;
                bulk = Some(Bulk::new(n));
            }
            Some("--pictures-base") => {
                let url = value("--pictures-base")?;
                let url = url.to_str().ok_or("--pictures-base takes a URL")?;
                base = Some(url.trim_end_matches('/').to_owned());
            }
            Some("--pictures-dir") => dir = Some(PathBuf::from(value("--pictures-dir")?)),
            Some(s) if s.starts_with("--") => return Err(format!("unknown option {s}")),
            _ if root.is_none() => root = Some(PathBuf::from(arg)),
            _ => return Err("only one store folder".to_owned()),
        }
    }
    let root = root.ok_or("no store folder given")?;
    match &mut bulk {
        Some(bulk) => {
            if let Some(base) = base {
                bulk.pictures_base = base;
            }
            bulk.pictures_dir = dir;
        }
        None if base.is_some() || dir.is_some() => {
            return Err("--pictures-base and --pictures-dir go with --bulk".to_owned());
        }
        None => {}
    }
    Ok(Args { root, bulk })
}

fn main() -> ExitCode {
    let args = match parse(std::env::args_os().skip(1)) {
        Ok(args) => args,
        Err(e) => {
            eprintln!("postrinch-demo: {e}\n{USAGE}");
            return ExitCode::FAILURE;
        }
    };
    let pictures = args.bulk.as_ref().is_some_and(|b| b.pictures_dir.is_some());
    match postrinch_demo::seed_with(&args.root, &jiff::Zoned::now(), args.bulk) {
        Ok(s) => {
            println!(
                "Seeded {}: {} accounts, {} conversations ({} messages), {} events, {} views, {} rules, {} social views.",
                args.root.display(),
                s.accounts,
                s.threads,
                s.messages,
                s.events,
                s.views,
                s.rules,
                s.social_views
            );
            if pictures {
                println!(
                    "Senders whose pictures from the web to load: {}",
                    BulkGenerator::picture_senders().join(" ")
                );
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("postrinch-demo: {e}");
            ExitCode::FAILURE
        }
    }
}
