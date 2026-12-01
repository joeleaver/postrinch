//! Starting Postrinch while it runs: the store takes one opener, so the
//! second start asks the first, which holds it, to show its window, and
//! ends. The first listens on loopback and keeps where, with a key only
//! this person's programs can read, in `window.json` beside the store: two
//! windows over two stores never answer for each other.

use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Sender, channel};
use std::thread;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

/// How long a second start waits for the window: longer than the window
/// waits for what it says and then to be shown, so it hears the answer.
const ANSWER: Duration = Duration::from_secs(8);
/// How long the window waits for what a second start says, in all.
const SAY: Duration = Duration::from_secs(2);
/// How long the window has to be shown.
const SHOWN: Duration = Duration::from_secs(5);
/// The longest a line may be.
const MAX: usize = 16 * 1024;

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

/// Listen for second starts; `show` is called off the window's thread, and
/// says when the window is shown. The caller holds the store at `data_dir`, so what an earlier window left
/// there is replaced.
pub fn listen(
    data_dir: &Path,
    show: impl Fn(Option<String>, Sender<()>) + Send + 'static,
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
                if let Err(e) = stream.and_then(|s| answer(&s, &place.key, &show)) {
                    tracing::debug!("a second start: {e}");
                    // Not at once again, when it is accepting that fails.
                    thread::sleep(Duration::from_millis(50));
                }
            }
        })?;
    Ok(())
}

fn answer(
    mut stream: &TcpStream,
    key: &str,
    show: &impl Fn(Option<String>, Sender<()>),
) -> std::io::Result<()> {
    let asked: Show = serde_json::from_slice(&line(stream, SAY)?)?;
    if asked.key != key {
        return Err(std::io::Error::other("its key is not this window's"));
    }
    let (shown, is_shown) = channel();
    show(asked.token, shown);
    is_shown
        .recv_timeout(SHOWN)
        .map_err(|_| std::io::Error::other("the window did not show"))?;
    stream.write_all(b"shown\n")
}

/// The line `stream` sends, all of it within `wait`.
fn line(mut stream: &TcpStream, wait: Duration) -> std::io::Result<Vec<u8>> {
    let end = Instant::now() + wait;
    let mut line = Vec::new();
    let mut some = [0; 1024];
    loop {
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() || line.len() > MAX {
            return Err(std::io::Error::other("it did not finish what it says"));
        }
        stream.set_read_timeout(Some(left))?;
        let n = stream.read(&mut some)?;
        line.extend_from_slice(&some[..n]);
        if let Some(end) = line.iter().position(|b| *b == b'\n') {
            line.truncate(end);
            return Ok(line);
        }
        if n == 0 {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
    }
}

/// Ask the window that runs over `data_dir` to show itself: whether one
/// answered.
pub fn show_running(data_dir: &Path) -> bool {
    let token = ["XDG_ACTIVATION_TOKEN", "DESKTOP_STARTUP_ID"]
        .into_iter()
        .filter_map(|name| std::env::var(name).ok())
        .find(|token| !token.is_empty());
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
    let mut stream = TcpStream::connect_timeout(&addr, ANSWER)?;
    allow_to_front(place.pid);
    let show = Show {
        key: place.key,
        token,
    };
    let mut asked = serde_json::to_vec(&show)?;
    asked.push(b'\n');
    stream.write_all(&asked)?;
    match line(&stream, ANSWER)?.as_slice() {
        b"shown" => Ok(()),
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

/// Write `bytes` whole, where only this person reads them. On Windows the
/// store's folder is the person's own already.
fn keep(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let new = path.with_extension("new");
    // Made afresh, so it never keeps an older file's permissions.
    match std::fs::remove_file(&new) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(&new)?.write_all(bytes)?;
    std::fs::rename(&new, path)
}

#[cfg(test)]
#[path = "instance_tests.rs"]
mod tests;
