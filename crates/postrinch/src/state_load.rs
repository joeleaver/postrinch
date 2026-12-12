//! Keeping what the window shows loaded, through the loader: the
//! effects that ask for each thing again whenever what it depends on
//! changes.

use postrinch_commands::Commands;
use postrinch_model::EmailAddress;
use rinch::Effect;
use rinch::prelude::*;

use crate::loader::{self, Request};
use crate::notice_object::{Object, Thing};
use crate::picking_ui::Acting;
use crate::recent;
use crate::state::{SettingsSection, State, View};

impl State {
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
        crate::search_ready::watch(commands, self);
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
            let find = self.people_find.get();
            if !find.part.trim().is_empty() {
                people(Request::People(find));
            }
        });
        let labels = ask.clone();
        Effect::new(move || {
            self.revision.get();
            // The toolbar's menus act on the selection or the open row;
            // the right-click menu on the row it opened on.
            let acting = if self.labelling.get() || self.picking.moving.get() {
                Acting::Targets
            } else if self.picking.menu_open.get() {
                Acting::MenuRow
            } else {
                return;
            };
            let mut accounts: Vec<EmailAddress> = Vec::new();
            for (account, _, _) in untracked(|| self.acting_on(acting)) {
                if !accounts.contains(&account) {
                    accounts.push(account);
                }
            }
            let Some(first) = accounts.first() else {
                return;
            };
            let loading = self
                .error
                .start_unasked("load the labels", Object::account(first));
            labels(Request::Labels(accounts, loading));
        });
        self.watch_picking();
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
}
