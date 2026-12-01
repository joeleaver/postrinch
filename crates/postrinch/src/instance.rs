//! Starting Postrinch while it runs: the store takes one opener, so the
//! second start asks the first, which holds it, to show its window, and
//! ends. The first listens on loopback and keeps where, with a key only
//! this person's programs can read, in `window.json` beside the store: two
//! windows over two stores never answer for each other.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use serde::{Deserialize, Serialize};

/// How long either side waits for the other.
const WAIT: Duration = Duration::from_secs(5);
/// The longest a line may be.
const MAX: u64 = 16 * 1024;

/// Where the running window listens.
#[derive(Debug, Serialize, Deserialize)]
struct Place {
    port: u16,
    key: String,
    pid: u32,
}

/// What a second start asks.
#[derive(Debug, Serialize, Deserialize)]
struct Show {
    key: String,
    /// The desktop's leave to come to the front (Wayland, X11).
    token: Option<String>,
}

fn path(data_dir: &Path) -> PathBuf {
    data_dir.join("window.json")
}

/// Listen for second starts; `show` is called off the window's thread. The
/// caller holds the store at `data_dir`, so what an earlier window left
/// there is replaced.
pub fn listen(
    data_dir: &Path,
    show: impl Fn(Option<String>) + Send + 'static,
) -> std::io::Result<()> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let place = Place {
        port: listener.local_addr()?.port(),
        key: format!("{:032x}", rand::random::<u128>()),
        pid: std::process::id(),
    };
    keep(&path(data_dir), &serde_json::to_vec(&place)?)?;
    thread::Builder::new()
        .name("second-start".into())
        .spawn(move || {
            for stream in listener.incoming() {
                // One that fails or hangs up is only not shown.
                if let Ok(stream) = stream
                    && let Err(e) = answer(&stream, &place.key, &show)
                {
                    tracing::debug!("a second start: {e}");
                }
            }
        })?;
    Ok(())
}

fn answer(
    mut stream: &TcpStream,
    key: &str,
    show: &impl Fn(Option<String>),
) -> std::io::Result<()> {
    stream.set_read_timeout(Some(WAIT))?;
    let mut line = String::new();
    BufReader::new(stream.take(MAX)).read_line(&mut line)?;
    let asked: Show = serde_json::from_str(&line)?;
    if asked.key != key {
        return Err(std::io::Error::other("its key is not this window's"));
    }
    show(asked.token);
    stream.write_all(b"shown\n")
}

/// Ask the window that runs over `data_dir` to show itself: whether one
/// answered.
pub fn show_running(data_dir: &Path) -> bool {
    let token = std::env::var("XDG_ACTIVATION_TOKEN")
        .or_else(|_| std::env::var("DESKTOP_STARTUP_ID"))
        .ok();
    match ask(data_dir, token) {
        Ok(()) => true,
        Err(e) => {
            tracing::debug!("no running window answered: {e}");
            false
        }
    }
}

fn ask(data_dir: &Path, token: Option<String>) -> std::io::Result<()> {
    let place: Place = serde_json::from_slice(&std::fs::read(path(data_dir))?)?;
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, place.port));
    let mut stream = TcpStream::connect_timeout(&addr, WAIT)?;
    stream.set_read_timeout(Some(WAIT))?;
    allow_to_front(place.pid);
    let show = Show {
        key: place.key,
        token,
    };
    let mut line = serde_json::to_vec(&show)?;
    line.push(b'\n');
    stream.write_all(&line)?;
    let mut said = String::new();
    BufReader::new((&stream).take(MAX)).read_line(&mut said)?;
    match said.trim_end() {
        "shown" => Ok(()),
        _ => Err(std::io::Error::other("it did not say its window is shown")),
    }
}

/// Windows lets a program come to the front only with the leave of the one
/// in front, which this start is.
#[cfg(windows)]
fn allow_to_front(pid: u32) {
    use windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;
    // SAFETY: no pointers; failing leaves things as they were.
    unsafe {
        AllowSetForegroundWindow(pid);
    }
}

#[cfg(not(windows))]
fn allow_to_front(_pid: u32) {}

/// Write `bytes` where only this person reads them. On Windows the store's
/// folder is the person's own already.
fn keep(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    // Made afresh, so it never keeps an older file's permissions.
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)?.write_all(bytes)
}

#[cfg(test)]
#[path = "instance_tests.rs"]
mod tests;
