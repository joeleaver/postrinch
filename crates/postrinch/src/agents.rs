//! Agents: the app listens on loopback for `postrinch-mcp` (see
//! `postrinch-agents`), and Settings › Agents makes, changes and removes
//! them. The agents file is small and local, so it is read and written
//! here, on the UI thread.

use std::collections::HashSet;
use std::sync::Arc;

use postrinch_agents::connect::{self, Changes, Outcome};
use postrinch_agents::setup::{bridge_path, command_snippet, json_snippet, toml_snippet};
use postrinch_agents::{Agent, Agents, App, Changed, Chosen, Reach, Remote, serve, wire};
use postrinch_commands::Commands;
use postrinch_model::EmailAddress;
use postrinch_store::social_account_key;

use crate::notice_object::{Object, Thing};
use crate::state::State;
use crate::sync::SyncHandle;

/// The dialog Settings › Agents has open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentDialog {
    /// Connect an app (`app` set), set one up by hand (`app` none), or
    /// change an agent's accounts (`editing` set).
    Connect {
        app: Option<App>,
        editing: Option<Agent>,
    },
    /// An agent made: its key, shown this once, and the entry to paste.
    Ready(Ready),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ready {
    pub name: String,
    pub reach: String,
    pub key: String,
    /// Why the app could not be set up by itself, when it was asked to be.
    pub trouble: Option<String>,
    pub json: String,
    pub toml: String,
    pub command: String,
}

/// Listen for agents. A change an agent makes reloads what the window shows
/// and wakes sync's sender, as the window's own changes do; a change to
/// rules also wakes sync, to give Gmail the rules, and the rules runner;
/// a change to views only reloads the window.
/// With `sync`, agents can also make, rename and delete labels at the
/// account's provider, and change Google accounts' calendars.
pub fn start(commands: Commands, state: State, sync: Option<SyncHandle>) {
    let Some(path) = Agents::default_path() else {
        state.agents_off.set(Some(
            "Agents cannot connect: this system has no settings folder.".into(),
        ));
        return;
    };
    let remote = sync
        .clone()
        .map(|sync| Arc::new(crate::remote_mail::RemoteMail::of(&sync)) as Arc<dyn Remote>);
    let wakes = sync.map(|s| (s.send, s.wake));
    let on_change: serve::OnChange = Arc::new(move |changed: &Changed| {
        // Views stay here: nothing for sync to send. Social's changes go
        // by its engine.
        if let Some((send, wake)) = &wakes
            && !matches!(
                changed,
                Changed::Views | Changed::Answers | Changed::Calendar | Changed::Social(_)
            )
        {
            send.notify_one();
            if matches!(changed, Changed::Rules(_)) {
                wake.notify_one();
            }
        }
        if let Changed::Rules(account) = changed {
            crate::rules::due_now(account.clone());
        }
        if let Changed::Social(account) = changed {
            social_changed(state, account.clone());
        }
        state.revision.update_send(|n| *n += 1);
    });
    let addr = wire::addr();
    let hooks = serve::Hooks {
        on_change,
        remote,
        ink: Arc::new(crate::fonts::FieldInk),
    };
    if let Err(e) = serve::start(&addr, commands, path, hooks) {
        // Another Postrinch is answering there, or something else holds it.
        tracing::warn!("agents cannot connect: listening at {addr} failed: {e}");
        let port = addr.rsplit(':').next().unwrap_or(&addr).to_owned();
        state.agents_off.set(Some(format!(
            "Agents cannot connect: another program is using Postrinch\u{2019}s port ({port}). Close it, or the other Postrinch, and reopen."
        )));
    }
}

/// An agent changed Social: what it shows loads again, and the engine
/// sends at once what the change left to send (read markers), as when the
/// person makes it. On the window's thread, where the engine is.
fn social_changed(state: State, account: Option<String>) {
    rinch::run_on_main_thread(move || {
        if let Some(account) = &account {
            crate::social_engine::nudge_outbox(account);
        }
        state.social.changed.update(|n| *n += 1);
    });
}

/// How an agent's reach reads.
pub fn reach_line(reach: &Reach) -> String {
    match reach {
        Reach::Every => "Every account, and any you add".to_owned(),
        Reach::Only(chosen) if chosen.is_empty() => "No accounts".to_owned(),
        Reach::Only(chosen) => chosen
            .mail
            .iter()
            .map(ToString::to_string)
            .chain(chosen.social.iter().map(|actor| social_choice(actor)))
            .collect::<Vec<_>>()
            .join(", "),
    }
}

impl State {
    /// Read the agents file into Settings.
    pub fn load_agents(self) {
        let read = self.notice.start_unasked("read the agents", "");
        if let Some(agents) = read.ended(open()) {
            self.agent_list.set(agents.list().to_vec());
        }
    }

    /// The name the Connect dialog starts with: the app's, unless an agent
    /// connecting it would not replace has that name already.
    pub fn agent_name_for(self, app: Option<App>) -> String {
        let base = app.map_or("My agent", App::name);
        open().map_or_else(
            |_| base.to_owned(),
            |agents| {
                let replaced: Vec<String> = app
                    .map(|app| connect::would_replace(&agents, app))
                    .unwrap_or_default()
                    .into_iter()
                    .map(|a| a.id)
                    .collect();
                agents.free_name_ignoring(base, &replaced)
            },
        )
    }

    /// The names of the agents connecting `app` would replace.
    pub fn agents_replaced_by(self, app: App) -> Vec<String> {
        open().map_or_else(
            |_| Vec::new(),
            |agents| {
                connect::would_replace(&agents, app)
                    .into_iter()
                    .map(|a| a.name)
                    .collect()
            },
        )
    }

    /// Make an agent; connect its app, or show its key to paste.
    pub fn make_agent(self, app: Option<App>, name: &str, reach: Reach) {
        let attempt = self
            .notice
            .start("make an agent", app.map_or("", App::name));
        let mut agents = match open() {
            Ok(a) => a,
            Err(e) => return attempt.failed(e),
        };
        let reach_text = reach_line(&reach);
        let bridge = bridge_path();
        let made = match connect::connect(&mut agents, app, name, reach, &bridge) {
            Ok(made) => made,
            Err(e) => return attempt.failed(e),
        };
        let trouble = match made.outcome {
            Outcome::ByHand => None,
            Outcome::Added { changes, .. } => {
                let app = app.expect("only an app is added to");
                self.agent_dialog.set(None);
                attempt.said(added_text(app, &changes));
                self.load_agents();
                return;
            }
            Outcome::Trouble { error, changes } => Some(format!(
                "{} could not be set up by itself: {error}. Paste this instead{}.{}",
                app.map_or("The app", App::name),
                // Another file took the new entry: the one that did not may
                // still hold an old one, whose key no longer works.
                if changes.replaced.is_empty() {
                    ""
                } else {
                    ", in place of Postrinch\u{2019}s old entry there"
                },
                changes_text(&changes),
            )),
        };
        // Made; what the app's settings did not take, the dialog says.
        attempt.done();
        let entry = made.entry;
        self.agent_dialog.set(Some(AgentDialog::Ready(Ready {
            name: made.agent.name.clone(),
            reach: reach_text,
            json: json_snippet(&entry, &bridge, &made.key),
            toml: toml_snippet(&entry, &bridge, &made.key),
            command: command_snippet(&bridge, &made.key),
            key: made.key,
            trouble,
        })));
        self.load_agents();
    }

    /// A social account removed, or just added: no agent sees it, so one
    /// added again is not given to an agent again unasked.
    pub fn forget_social_in_agents(self, actor: &str) {
        let attempt = self.notice.start_unasked(
            "take a removed account from agents",
            Object::social_account(actor),
        );
        let forgot = open().and_then(|mut agents| {
            agents
                .forget_social_accounts(|a| a.eq_ignore_ascii_case(actor))
                .map_err(|e| e.to_string())
        });
        if attempt.ended(forgot) == Some(true) {
            self.load_agents();
        }
    }

    /// At the start, the social accounts that are not here: one whose
    /// removal could not reach the agents file (it could not be written,
    /// or the app stopped first) goes from it now, before it can be added
    /// again. Each by itself, under the notice its removal gave.
    pub fn forget_absent_social_in_agents(self, here: &HashSet<String>) {
        let attempt = self.notice.start_unasked(
            "take removed accounts from agents",
            Object::new("absent social accounts"),
        );
        let Some(agents) = attempt.ended(open()) else {
            return;
        };
        let absent = agents.social_accounts_not(|a| here.contains(&social_account_key(a)));
        for actor in absent {
            self.forget_social_in_agents(&actor);
        }
    }

    /// Change which accounts an agent sees.
    pub fn change_reach(self, agent: &Agent, reach: Reach) {
        let attempt = self
            .notice
            .start("change an agent's reach", agent_object(agent));
        let result =
            open().and_then(|mut a| a.set_reach(&agent.id, reach).map_err(|e| e.to_string()));
        if attempt.ended(result).is_none() {
            return;
        }
        self.agent_dialog.set(None);
        self.load_agents();
    }

    /// Remove an agent, and its entries from every app's settings.
    pub fn remove_agent(self, agent: &Agent) {
        let attempt = self.notice.start("remove an agent", agent_object(agent));
        let mut agents = match open() {
            Ok(a) => a,
            Err(e) => return attempt.failed(e),
        };
        if let Err(e) = agents.remove(&agent.id) {
            return attempt.failed(e);
        }
        let done = connect::disconnect(agent);
        let mut text = match (&agent.setup, done.files.is_empty()) {
            (_, false) => format!(
                "Removed {}, and its entry from {}.",
                agent.name,
                files_line(&done.files)
            ),
            (Some(setup), true) => format!(
                "Removed {}. {}\u{2019}s settings no longer held its entry.",
                agent.name,
                setup.app.name()
            ),
            (None, true) => format!(
                "Removed {}. Take its entry out of the app\u{2019}s settings too.",
                agent.name
            ),
        };
        for e in &done.trouble {
            text.push_str(&format!(" It may still be in {e}."));
        }
        if done.trouble.is_empty() {
            attempt.said(text);
        } else {
            attempt.done_but(text);
        }
        self.load_agents();
    }
}

/// An agent, as an action's notices name it.
fn agent_object(agent: &Agent) -> Object {
    Object::new(agent.id.clone()).of(Thing::Agent(agent.id.clone()))
}

/// The reach a Connect dialog's choices make: its mail accounts and its
/// social accounts, by actor.
pub fn reach_of(every: bool, mail: &[EmailAddress], social: &[String]) -> Reach {
    if every {
        Reach::Every
    } else {
        Reach::Only(Chosen {
            mail: mail.to_vec(),
            social: social.to_vec(),
        })
    }
}

/// A social account as the choice of accounts names it: apart from the
/// mail account of the same address, which is given apart.
pub fn social_choice(actor: &str) -> String {
    format!("{actor} (Social)")
}

/// What the notice says once `app` is set up.
fn added_text(app: App, changes: &Changes) -> String {
    let what = match app {
        App::Claude => "Added to Claude, for its Chat and Code tabs and the terminal",
        App::Codex => "Added to Codex",
        App::Cursor => "Added to Cursor",
    };
    format!(
        "{what}. Restart {} to connect it.{}",
        app.name(),
        changes_text(changes)
    )
}

/// What connecting did to other agents, after a space; or nothing.
fn changes_text(changes: &Changes) -> String {
    let mut text = replaced_text(&changes.replaced);
    let left: Vec<String> = changes.left.iter().map(|a| a.name.clone()).collect();
    match left.len() {
        0 => {}
        1 => text.push_str(&format!(
            " {}\u{2019}s entry came out of Claude\u{2019}s settings; it still works where it is set up.",
            left[0]
        )),
        _ => text.push_str(&format!(
            " The entries of {} came out of Claude\u{2019}s settings; they still work where they are set up.",
            and_list(&left)
        )),
    }
    text
}

/// " It replaces A and B: …", or nothing when nothing was replaced.
pub fn replaced_text(replaced: &[Agent]) -> String {
    let names: Vec<String> = replaced.iter().map(|a| a.name.clone()).collect();
    match names.len() {
        0 => String::new(),
        1 => format!(
            " It replaces {}: that key no longer works, and rules that asked it ask this one.",
            names[0]
        ),
        _ => format!(
            " It replaces {}: their keys no longer work, and rules that asked them ask this one.",
            and_list(&names)
        ),
    }
}

/// "A", "A and B", "A, B and C".
pub fn and_list(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// The files, with the home folder as `~`.
pub fn files_line(files: &[std::path::PathBuf]) -> String {
    and_list(&files.iter().map(|f| tilde(f)).collect::<Vec<_>>())
}

/// A path, with the home folder as `~`.
pub fn tilde(path: &std::path::Path) -> String {
    match dirs::home_dir().and_then(|home| path.strip_prefix(home).ok().map(ToOwned::to_owned)) {
        Some(rest) => format!("~/{}", rest.display()),
        None => path.display().to_string(),
    }
}

fn open() -> Result<Agents, String> {
    let path = Agents::default_path().ok_or("This system has no settings folder.")?;
    Agents::load(&path).map_err(|e| e.to_string())
}
