//! What the window shows, as signals, and loading it through the commands.

use std::collections::HashSet;

use std::collections::HashMap;

use postrinch_commands::{
    AccountInfo, Commands, LabelChoice, SearchResults, Sidebar, Thread, ThreadPage, ViewEntry,
    ViewTally,
};
use postrinch_model::EmailAddress;
use rinch::prelude::*;
use rinch::{Effect, batch};

use crate::appearance::{Appearance, Settings, is_dark, system_prefers_dark};
use crate::changes::Change;
use crate::conversations::{OpenInFull, Opened, Order, ShowMail};
use crate::loader::{self, Request};
use crate::notice_board::NoticeBoard;
use crate::notice_object::{Object, Thing};
use crate::reading::{AfterMove, MarkRead};
use crate::recent;
use crate::sync::AccountSync;
use crate::ui::LabelEdit;
use crate::ui::list::RowId;

/// The panes' widths until the person drags them.
pub const SIDEBAR_WIDTH: f32 = 240.0;
pub const LIST_WIDTH: f32 = 420.0;

/// How many more threads "Show more" loads.
pub const PAGE: usize = 100;

/// The window's pages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum View {
    Mail,
    Calendar,
    Social,
    Settings,
}

/// The parts of Settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsSection {
    Accounts,
    General,
    Reading,
    Notifications,
    Labels,
    Rules,
    Agents,
    Appearance,
    About,
}

/// The window's state. Every field is a signal, so this is `Copy`.
#[derive(Clone, Copy)]
pub struct State {
    /// The accounts and their labels.
    pub sidebar: Signal<Option<Sidebar>>,
    /// Every view, in the sidebar's order.
    pub views: Signal<Vec<ViewEntry>>,
    /// How many conversations each view has, by key.
    pub view_counts: Signal<HashMap<String, ViewTally>>,
    /// The open view's key.
    pub open_view: Signal<String>,
    /// The view being changed or made, or the search refined, in the
    /// view panel.
    pub view_edit: Signal<Option<crate::view_edit::ViewEdit>>,
    /// The panel's change whose moment to be saved has come.
    pub save_due: Signal<u64>,
    /// How many of the view's threads to show.
    pub shown: Signal<usize>,
    pub page: Signal<Option<ThreadPage>>,
    /// What the search box holds.
    pub search_draft: Signal<String>,
    /// The search being shown in place of the folder, if any.
    pub search: Signal<Option<String>>,
    /// The accounts the search looks in (every account for none).
    pub search_accounts: Signal<Vec<EmailAddress>>,
    /// Text narrowing the open view's list, never saved (list_bar.rs).
    pub list_filter: Signal<String>,
    /// What a sender or recipient picker is finding people by.
    pub people_find: Signal<String>,
    /// The people found, with what they were found by.
    pub people: Signal<(String, Vec<postrinch_commands::PersonEntry>)>,
    pub results: Signal<Option<SearchResults>>,
    /// Why the search as typed could not run (an unknown operator, a bad
    /// date), shown in place of its results.
    pub search_error: Signal<Option<String>>,
    /// Gmail's part of the search, for mail not downloaded yet.
    pub remote: Signal<Option<crate::remote_search::RemoteSearch>>,
    /// Whether the sidebar shows every label, hidden ones included.
    pub show_all: Signal<bool>,
    /// Whether the sidebar lists the views hidden from it too.
    pub show_hidden: Signal<bool>,
    /// Sidebar rows the person opened or closed (see `ui::labels`).
    pub toggled: Signal<HashSet<String>>,
    /// The open row: a conversation, or one message of it.
    pub selected: Signal<Option<RowId>>,
    /// Whether one message at a time shows the open message's whole
    /// conversation, as the person asked.
    pub whole_conversation: Signal<bool>,
    pub thread: Signal<Option<Thread>>,
    pub sync: Signal<Vec<AccountSync>>,
    /// Bumped whenever sync changed the store, so what is shown reloads.
    pub revision: Signal<u64>,
    /// The last account whose pass ended.
    pub pass_ended: Signal<Option<crate::sync::PassEnd>>,
    /// Sidebar rows opened or closed by the person (`row_open`).
    pub view_tree: Signal<std::collections::BTreeMap<String, bool>>,
    /// The label being renamed or coloured.
    pub editing: Signal<Option<LabelEdit>>,
    /// The label being made.
    pub making: Signal<Option<crate::ui::NewLabel>>,
    /// Downloads the person asked for that have finished, to forget.
    pub downloaded: Signal<Vec<(String, String)>>,
    /// Light, dark or the system's choice, as saved.
    pub appearance: Signal<Appearance>,
    /// When an opened conversation is marked read, as saved.
    pub mark_read: Signal<MarkRead>,
    /// What opens after the open conversation is archived or trashed.
    pub after_move: Signal<AfterMove>,
    /// Conversations or messages, which end at the top, and which messages
    /// open in full, as saved.
    pub show_mail: Signal<ShowMail>,
    pub order: Signal<Order>,
    pub open_in_full: Signal<OpenInFull>,
    /// The open conversation's messages shown in full.
    pub opened: Signal<Opened>,
    /// The labels the open conversation's account has, for the label menu.
    pub label_choices: Signal<Vec<LabelChoice>>,
    /// Whether the label menu is open.
    pub labelling: Signal<bool>,
    /// Whether the order menu over the list is open; the window's own keys
    /// leave its arrows, Enter and Escape to it (keys.rs).
    pub ordering: Signal<bool>,
    /// Whether the status line's detail is open.
    pub status_open: Signal<bool>,
    /// Actions shown but not yet in every list loaded (see changes.rs).
    pub pending: Signal<Vec<Change>>,
    /// Ticks when an opened conversation may be due to be marked read.
    pub read_due: Signal<u64>,
    /// Whether the system prefers dark (dark when it does not say).
    pub system_dark: Signal<bool>,
    /// The sidebar's and the thread list's widths, in px.
    pub sidebar_width: Signal<f32>,
    pub list_width: Signal<f32>,
    /// Which part of Settings is open.
    pub settings_section: Signal<SettingsSection>,
    /// Which page the window shows.
    pub view: Signal<View>,
    /// Settings' accounts, loaded while Settings is open.
    pub accounts: Signal<Vec<AccountInfo>>,
    /// The account Settings shows.
    pub account_shown: Signal<Option<EmailAddress>>,
    /// The account the person asked to remove, until they confirm.
    pub removing: Signal<Option<EmailAddress>>,
    /// What an account action wants the person to know.
    pub notice: NoticeBoard,
    /// Why agents cannot connect, when they cannot.
    pub agents_off: Signal<Option<String>>,
    /// The agents, read while Settings › Agents is open.
    pub agent_list: Signal<Vec<postrinch_agents::Agent>>,
    /// The dialog Settings › Agents has open.
    pub agent_dialog: Signal<Option<crate::agents::AgentDialog>>,
    /// The agent the person asked to remove, until they confirm.
    pub agent_removing: Signal<Option<postrinch_agents::Agent>>,
    /// The open thread's messages as they show, by message id.
    pub rendered: Signal<std::collections::HashMap<String, postrinch_commands::Rendered>>,
    /// The open thread's attached pictures, small, by
    /// `crate::attachments::key`.
    pub thumbnails: Signal<std::collections::HashMap<String, String>>,
    /// Messages whose pictures from the web the person asked to see.
    pub pictures_shown: Signal<HashSet<String>>,
    /// Senders whose pictures always load (saved in Settings).
    pub pictures_from: Signal<HashSet<String>>,
    /// The draft the compose dialog has open.
    pub composing: Signal<Option<crate::writing::Compose>>,
    /// Its form, and a message waiting to open after it.
    pub composer: crate::writing::Composer,
    /// Why the open draft could not be sent or kept.
    pub compose_error: Signal<Option<String>>,
    /// Mail on its way out and agents' proposals, oldest first.
    pub outgoing: Signal<Vec<postrinch_commands::Queued>>,
    /// Why sync is not running, when it is not.
    pub sync_off: Signal<Option<String>>,
    /// What the title bar says: what went wrong until it goes right, and
    /// what a success had to say.
    pub error: NoticeBoard,
    /// Where keeping the installed app current stands.
    pub update: Signal<crate::update::UpdateStatus>,
    /// A newer version downloaded and verified, waiting for a restart.
    pub update_ready: Signal<Option<String>>,
    /// Settings › Rules and its editor.
    pub rules: crate::rules_ui::RulesUi,
    /// The add-account dialog.
    pub adding: crate::add_account_run::AddUi,
    /// What closing the window does, and the tray.
    pub closing: crate::closing::Closing,
    /// An IMAP account's settings: its folders, signing in again.
    pub imap: crate::imap_settings_run::ImapUi,
    /// The invitations the reader shows.
    pub invitations: crate::invitations::Invitations,
    /// The calendar view.
    pub calendar: crate::calendar_ui::CalendarUi,
    /// The calendar open in the calendar's right pane.
    pub panel: crate::calendar_panel::Panel,
    /// Social mode.
    pub social: crate::social_ui::SocialUi,
    /// Desktop notices.
    pub notices: crate::notify::Notices,
}

impl State {
    /// The window's state, as the person's settings file has it.
    pub fn new() -> Self {
        Self::with(Settings::load())
    }

    /// The state with `settings`.
    pub fn with(settings: Settings) -> Self {
        Self {
            sidebar: Signal::new(None),
            views: Signal::new(Vec::new()),
            view_counts: Signal::new(HashMap::new()),
            open_view: Signal::new(crate::views::FIRST.to_owned()),
            view_edit: Signal::new(None),
            save_due: Signal::new(0),
            shown: Signal::new(PAGE),
            page: Signal::new(None),
            search_draft: Signal::new(String::new()),
            search: Signal::new(None),
            search_accounts: Signal::new(Vec::new()),
            list_filter: Signal::new(String::new()),
            people_find: Signal::new(String::new()),
            people: Signal::new((String::new(), Vec::new())),
            results: Signal::new(None),
            search_error: Signal::new(None),
            remote: Signal::new(None),
            show_all: Signal::new(false),
            show_hidden: Signal::new(false),
            toggled: Signal::new(HashSet::new()),
            selected: Signal::new(None),
            whole_conversation: Signal::new(false),
            thread: Signal::new(None),
            sync: Signal::new(Vec::new()),
            revision: Signal::new(0),
            pass_ended: Signal::new(None),
            view_tree: Signal::new(settings.view_tree.clone()),
            editing: Signal::new(None),
            making: Signal::new(None),
            downloaded: Signal::new(Vec::new()),
            appearance: Signal::new(settings.appearance),
            mark_read: Signal::new(settings.mark_read),
            after_move: Signal::new(settings.after_move),
            show_mail: Signal::new(settings.show_mail),
            order: Signal::new(settings.order),
            open_in_full: Signal::new(settings.open_in_full),
            opened: Signal::new(Opened::default()),
            label_choices: Signal::new(Vec::new()),
            labelling: Signal::new(false),
            ordering: Signal::new(false),
            status_open: Signal::new(false),
            pending: Signal::new(Vec::new()),
            read_due: Signal::new(0),
            sidebar_width: Signal::new(settings.sidebar_width.unwrap_or(SIDEBAR_WIDTH)),
            list_width: Signal::new(settings.list_width.unwrap_or(LIST_WIDTH)),
            system_dark: Signal::new(system_prefers_dark()),
            settings_section: Signal::new(SettingsSection::Accounts),
            view: Signal::new(View::Mail),
            accounts: Signal::new(Vec::new()),
            account_shown: Signal::new(None),
            removing: Signal::new(None),
            notice: NoticeBoard::new(),
            agents_off: Signal::new(None),
            agent_list: Signal::new(Vec::new()),
            agent_dialog: Signal::new(None),
            agent_removing: Signal::new(None),
            rendered: Signal::new(Default::default()),
            thumbnails: Signal::new(Default::default()),
            pictures_shown: Signal::new(HashSet::new()),
            pictures_from: Signal::new(settings.pictures_from.iter().cloned().collect()),
            composing: Signal::new(None),
            composer: crate::writing::Composer::default(),
            compose_error: Signal::new(None),
            outgoing: Signal::new(Vec::new()),
            sync_off: Signal::new(None),
            error: NoticeBoard::new(),
            update: Signal::new(crate::update::UpdateStatus::NotInstalled),
            update_ready: Signal::new(None),
            rules: crate::rules_ui::RulesUi::new(),
            adding: crate::add_account_run::AddUi::new(),
            imap: crate::imap_settings_run::ImapUi::new(),
            invitations: crate::invitations::Invitations::new(),
            calendar: crate::calendar_ui::CalendarUi::new(&settings),
            panel: crate::calendar_panel::Panel::new(),
            social: crate::social_ui::SocialUi::new(),
            closing: crate::closing::Closing::new(settings.on_close),
            notices: crate::notify::Notices::new(settings.notices.clone()),
        }
    }

    /// Keep what is shown loaded, through the loader: the sidebar and the
    /// folder's threads whenever sync changes the store or another folder
    /// is chosen, the open thread and the search likewise, and Settings'
    /// accounts while Settings is open.
    pub fn load(self, commands: &Commands) {
        let loader = match loader::start(commands.clone(), self) {
            Ok(loader) => loader,
            Err(e) => {
                self.error.start_unasked("start loading", "").failed(e);
                return;
            }
        };
        let ask = move |request: Request| {
            if let Err(e) = loader.send(request) {
                tracing::error!("{e}");
            }
        };
        self.watch_gone();
        // The views at once, so the first list can load.
        let loading = self.error.start_unasked(loader::LOAD_VIEWS, "");
        if let Some(views) = loading.ended(commands.views()) {
            self.views.set(views);
        }
        // Only when what it shows changes, not whenever the views reload.
        let shown_view = Memo::new(move || self.shown_view());
        // Likewise: the grouping reads the views, which every list's
        // answer reloads; a list asked again for that alone would ask
        // again for ever.
        let grouping = Memo::new(move || self.grouping());
        let lists = ask.clone();
        Effect::new(move || {
            self.revision.get();
            let Some(view) = shown_view.get() else {
                return;
            };
            let view = crate::views::filtered(view, &self.list_filter.get());
            let grouping = grouping.get();
            // Another list than before: show it as last loaded (or nothing,
            // rather than the list left) until the loader answers.
            let key = recent::ListKey {
                view: view.clone(),
                grouping,
            };
            if let Some(page) = recent::want(key) {
                self.page.set(page);
            }
            let of = Object::new(view.key.clone()).of(Thing::List(view.key.clone()));
            lists(Request::Lists {
                loading: self.error.start_unasked("load a list", of),
                view,
                shown: self.shown.get(),
                grouping,
            });
        });
        self.load_calendar(ask.clone());
        self.load_social(ask.clone());
        self.load_social_stream(ask.clone());
        self.load_social_post(ask.clone());
        self.keep_conversation();
        self.watch_messages();
        self.learn_social_people();
        self.count_social_asking();
        self.watch_calendar_panel();
        self.watch_leaving();
        self.watch_notices(ask.clone());
        self.load_accounts(ask.clone());
        Effect::new(move || {
            // Again when an agent changes them.
            self.revision.get();
            if self.view.get() == View::Settings
                && self.settings_section.get() == SettingsSection::Rules
            {
                let accounts: Vec<EmailAddress> = self
                    .accounts
                    .get()
                    .into_iter()
                    .map(|a| a.account.address)
                    .collect();
                self.rules.load(&accounts);
            }
        });
        Effect::new(move || {
            if self.view.get() == View::Settings
                && self.settings_section.get() == SettingsSection::Agents
            {
                self.load_agents();
            }
        });
        let search = ask.clone();
        Effect::new(move || {
            self.revision.get();
            search(Request::Search {
                query: self.search.get().map(|query| self.searching(query)),
                accounts: self.search_accounts.get(),
                grouping: grouping.get(),
            });
        });
        let people = ask.clone();
        Effect::new(move || {
            let part = self.people_find.get();
            if !part.trim().is_empty() {
                people(Request::People(part));
            }
        });
        let labels = ask.clone();
        Effect::new(move || {
            self.revision.get();
            if self.labelling.get()
                && let Some((account, thread, _)) = self.selected.get()
            {
                let of = Object::account(&account).of(Thing::thread(&account, &thread));
                let loading = self.error.start_unasked("load the labels", of);
                labels(Request::Labels(account, loading));
            }
        });
        Effect::new(move || {
            self.revision.get();
            ask(Request::Thread {
                thread: self
                    .selected
                    .get()
                    .map(|(account, thread, _)| self.opening(account, thread)),
                pictures: Box::new(crate::pictures::Pictures {
                    messages: self.pictures_shown.get(),
                    senders: self.pictures_from.get(),
                }),
            });
        });
        self.download_open();
        Effect::new(move || crate::actions::finished(&self.downloaded.get()));
        self.watch_remote();
    }

    /// Show the threads that match what the search box holds.
    pub fn run_search(self) {
        let query = self.search_draft.get();
        let refining = self.view_edit.with(|e| {
            e.as_ref()
                .is_some_and(|e| e.kind == crate::view_edit::Editing::Search)
        });
        batch(|| {
            self.selected.set(None);
            self.view.set(View::Mail);
            if refining {
                self.change_edit(|v| v.query = query.clone());
                return;
            }
            // A search from the box starts over in every account, and
            // closes the panel on whatever was being changed (kept).
            self.finish_edit();
            self.list_filter.set(String::new());
            self.search_accounts.set(Vec::new());
            self.search.set((!query.trim().is_empty()).then_some(query));
        });
    }

    /// Go back from search results to the folder.
    pub fn close_search(self) {
        let refining = self.view_edit.with(|e| {
            e.as_ref()
                .is_some_and(|e| e.kind == crate::view_edit::Editing::Search)
        });
        batch(|| {
            self.search.set(None);
            self.search_draft.set(String::new());
            self.search_accounts.set(Vec::new());
            if refining {
                self.view_edit.set(None);
            }
        });
    }

    /// Whether the window is dark now.
    pub fn dark(self) -> bool {
        is_dark(self.appearance.get(), self.system_dark.get())
    }

    /// Choose light, dark or the system's, and save the choice.
    pub fn set_appearance(self, appearance: Appearance) {
        self.appearance.set(appearance);
        let mut settings = Settings::load();
        settings.appearance = appearance;
        let attempt = self.error.start("choose the appearance", "");
        let saved = settings.save();
        attempt.ended(saved.map_err(|e| format!("The appearance was not saved: {e}")));
    }

    /// Keep the panes' widths for next time.
    pub fn save_pane_widths(self) {
        let mut settings = Settings::load();
        settings.sidebar_width = Some(self.sidebar_width.get());
        settings.list_width = Some(self.list_width.get());
        if let Err(e) = settings.save() {
            tracing::warn!("the pane widths were not saved: {e}");
        }
    }
}
