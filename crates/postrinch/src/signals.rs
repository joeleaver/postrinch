//! Quitting when the system asks: `SIGTERM` (`kill <pid>`, a session
//! manager at logout) and `SIGINT` (Ctrl+C in the terminal it was started
//! from) quit the way the window's own Quit does, through rinch's normal
//! shutdown, so what is saved as the window closes (a view panel's last
//! change, `edit_saves.rs`) is saved. Nothing is asked about unfinished
//! work, as the Quit with nothing open would: the system wants the process
//! gone, and there may be nobody at the window to answer.
//!
//! A signal handler may do almost nothing, and `rinch::exit` takes a lock,
//! so a thread of its own waits for the signals (signal-hook's iterator)
//! and asks rinch to end from there. A second signal, while the first quit
//! is still under way, ends the process the way that signal does by default:
//! a window stuck shutting down still goes when asked again.
//!
//! Unix only. Windows sends neither signal; a windowed program is ended
//! there by a window message, which rinch handles itself. (Ctrl+C in a
//! console Postrinch was started from and attached to, `main.rs`, is a
//! console event this does not catch.)

/// The signals that quit, by their number and how the log names them.
#[cfg(unix)]
const QUIT_ON: [(i32, &str); 2] = [
    (signal_hook::consts::SIGTERM, "SIGTERM"),
    (signal_hook::consts::SIGINT, "SIGINT"),
];

/// Quit when one of `QUIT_ON` arrives, from now on. Called before
/// `App::run`: a signal that comes before the window opens ends the run
/// before it starts (joeleaver/rinch#3015).
#[cfg(unix)]
pub fn quit_on_signals() {
    if let Err(e) = watch_signals(QUIT_ON.map(|(n, _)| n), rinch::exit) {
        tracing::warn!("Postrinch will not quit cleanly when the system asks: {e}");
    }
}

#[cfg(not(unix))]
pub fn quit_on_signals() {}

/// Catch `signals` and call `quit` on a thread of its own when the first
/// arrives (later ones end the process as they would by default).
#[cfg(unix)]
fn watch_signals(
    signals: impl IntoIterator<Item = i32>,
    quit: impl Fn() + Send + 'static,
) -> std::io::Result<()> {
    let mut caught = signal_hook::iterator::Signals::new(signals)?;
    std::thread::Builder::new()
        .name("quit-on-signal".into())
        .spawn(move || {
            on_each(caught.forever(), quit, |signal| {
                // For SIGTERM and SIGINT this does not return: the process
                // ends. It fails only for a signal signal-hook cannot emulate.
                if let Err(e) = signal_hook::low_level::emulate_default_handler(signal) {
                    tracing::warn!("cannot end at once on {}: {e}", name(signal));
                }
            });
        })?;
    Ok(())
}

/// `quit` on the first of `signals`, `again` on every one after it.
#[cfg(unix)]
fn on_each(signals: impl IntoIterator<Item = i32>, quit: impl Fn(), again: impl Fn(i32)) {
    let mut quitting = false;
    for signal in signals {
        if quitting {
            tracing::warn!("{} again while quitting: ending now", name(signal));
            again(signal);
        } else {
            tracing::info!("{}: quitting", name(signal));
            quitting = true;
            quit();
        }
    }
}

/// How the log names `signal`.
#[cfg(unix)]
fn name(signal: i32) -> String {
    QUIT_ON
        .iter()
        .find(|(n, _)| *n == signal)
        .map_or_else(|| format!("signal {signal}"), |(_, name)| (*name).into())
}

#[cfg(all(test, unix))]
#[path = "signals_tests.rs"]
mod tests;
