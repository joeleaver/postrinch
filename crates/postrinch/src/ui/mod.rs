//! The window: a header over the sidebar, the thread list and the reader.

mod about;
mod about_video;
mod add_account;
mod add_account_choose;
mod add_account_import;
mod add_account_servers;
mod add_account_sign_in;
mod agent_dialogs;
mod agents_settings;
mod ask;
mod attachment_cards;
mod calendar_month;
mod calendar_pane;
mod calendar_pane_asks;
mod calendar_side;
mod calendar_view;
mod category_picker;
mod chooser;
pub(crate) mod compose;
mod compose_close;
mod compose_files;
mod event_delete;
mod event_editor;
mod event_notes;
mod event_pane;
mod general_settings;
mod icons;
mod imap_account;
mod invitation_card;
mod keys;
mod label_edit;
mod label_menu;
mod label_new;
mod label_picker;
mod labels;
mod leave_event;
pub(crate) mod list;
mod list_bar;
mod list_head;
mod list_order;
mod list_row;
mod logo;
mod move_menu;
mod notices_settings;
mod outgoing;
mod palette;
mod panel;
mod people_picker;
mod quit_dialog;
mod rail;
mod reader;
mod reader_batch;
mod reading_settings;
mod row_menu;
mod rule_editor;
mod rule_editor_asks;
mod rule_editor_notes;
mod rule_from_message;
mod rule_pickers;
mod rule_run_dialog;
mod rules_page;
mod search;
mod settings;
mod share_card;
mod sidebar;
mod sign_in_again;
mod social;
mod social_account;
mod social_add;
mod social_ask;
mod social_composer;
mod social_controls;
mod social_delete;
mod social_directory;
mod social_discard_ask;
mod social_drafts;
mod social_head;
mod social_invites;
mod social_join;
mod social_leave;
mod social_lightbox;
mod social_list;
mod social_media;
pub mod social_message;
mod social_messages;
mod social_new_message;
mod social_panel;
mod social_panel_places;
mod social_person;
mod social_post_card;
mod social_profile;
mod social_reader;
mod social_reader_post;
mod social_scroll;
mod social_sidebar;
mod social_stop_edit;
mod social_stream;
#[cfg(test)]
mod social_test_window;
mod social_thread;
mod social_tray;
mod social_video;
#[cfg(test)]
mod social_visual_checks;
#[cfg(test)]
mod social_visual_media_tests;
#[cfg(test)]
mod social_visual_tests;
#[cfg(test)]
mod social_visual_window;
mod social_writer;
mod social_writer_article;
mod social_writer_bar;
mod social_writer_memo;
mod social_writer_preview;
mod splitter;
mod status_line;
mod style;
pub(crate) mod thread_actions;
mod trash_ask;

mod view_panel;
pub(crate) mod view_panel_mail;

use std::rc::Rc;

use postrinch_commands::Commands;
use postrinch_store::Store;
use rinch::prelude::*;

use crate::state::{State, View};
use crate::sync;
use crate::{actions, agents, appearance, changes, update};

/// Colours that tell accounts apart, in the order accounts were added. They
/// stay clear of the blue that marks what is chosen.
const ACCOUNT_COLORS: [&str; 5] = ["#7a4fc2", "#c2621a", "#2f8a55", "#c2417a", "#5b6170"];

pub use label_edit::LabelEdit;
pub use label_new::NewLabel;
pub use rail::unread_total;

pub fn account_color(index: usize) -> &'static str {
    ACCOUNT_COLORS[index % ACCOUNT_COLORS.len()]
}

/// The whole window, over one store.
pub fn app(__scope: &mut RenderScope, state: State, store: Store) -> NodeHandle {
    let commands = Rc::new(Commands::new(store.clone()));
    crate::tidy::start(&store, state);
    let sync = match sync::start(
        store,
        state.sync,
        state.revision,
        state.pass_ended,
        state.social.accounts.live(state),
    ) {
        Ok((handle, google_off)) => {
            // IMAP accounts sync all the same.
            if let Some(off) = google_off {
                tracing::warn!("{} ({})", off.said, off.detail);
                state.sync_off.set(Some(off.said.to_owned()));
            }
            Some(handle)
        }
        Err(off) => {
            tracing::error!("{} ({})", off.said, off.detail);
            state.sync_off.set(Some(off.said.to_owned()));
            None
        }
    };
    changes::start(
        (*commands).clone(),
        state,
        sync.as_ref().map(|s| s.send.clone()),
    );
    agents::start((*commands).clone(), state, sync.as_ref().cloned());
    if let Some(sync) = &sync {
        crate::rules_ui::set_sender(sync.send.clone());
        // An IMAP account's Folders list, read while its page is shown.
        state.imap.folders.follow(
            crate::imap_folders::Reader::of(sync),
            state.notice,
            move || settings::imap_page(state),
            state.pass_ended,
        );
    }
    crate::rules::start(
        (*commands).clone(),
        sync.as_ref().map(|s| s.send.clone()),
        state.revision,
        state.notice,
    );
    actions::init(commands.clone(), sync);
    update::start(state);
    state.social.video.prepare();
    state.mark_read_when_opened();
    state.look_up_invitations();
    state.save_edits_as_they_come();
    crate::save_soon::save_waiting_on_close();
    state.open_by_setting();
    crate::pictures::fetch_web_pictures();
    appearance::watch_system(state.system_dark);
    state.load(&commands);
    crate::tray::start(state);
    let brand: SectionRenderer = Rc::new(|__scope| {
        rsx! {
            div { class: "brand",
                {logo::logo(__scope)}
                span { "postrinch" }
            }
        }
    });
    let status: SectionRenderer = Rc::new(move |__scope| title_status(__scope, state));
    let window = rsx! {
        ThemeProvider {
            dark_mode_fn: Rc::new(move || state.dark()),
        BorderlessWindow {
            title: "",
            radius: "md",
            left_section: Some(brand),
            right_section: Some(status),
            on_minimize: minimize_current_window,
            on_maximize: toggle_maximize_current_window,
            on_close: move || state.close_window(),
            div { class: "app",
                style { {palette::LIGHT} }
                if state.dark() {
                    style { {palette::DARK} }
                }
                style { {style::CSS} }
                style { {postrinch_render::HOST_CSS} }
                style { {agents_settings::CSS} }
                style { {compose::CSS} }
                style { {search::CSS} }
                style { {outgoing::CSS} }
                style { {about::CSS} {add_account::CSS} {add_account_import::CSS} {add_account_servers::CSS} {imap_account::CSS} }
                style { {thread_actions::CSS} {label_menu::CSS} {row_menu::CSS} {reader_batch::CSS} }
                style { {rules_page::CSS} {rule_editor::CSS} {rule_from_message::CSS} {rule_run_dialog::CSS} }
                style { {list_head::CSS} {attachment_cards::CSS} {invitation_card::CSS} {share_card::CSS} {compose_files::CSS} {label_new::CSS} }
                style { {rail::CSS} {status_line::CSS} }
                style { {social::CSS} {social_sidebar::CSS} {social_head::CSS} {social_panel_places::CSS} {social_controls::CSS} }
                style { {social_messages::CSS} {social_new_message::CSS} {social_person::CSS} {social_stream::CSS} {social_message::CSS} {social_media::CSS} {social_video::CSS} {social_lightbox::CSS} {social_thread::CSS} {social_composer::CSS} {social_tray::CSS} {social_delete::CSS} }
                style { {social_list::CSS} {social_post_card::CSS} {social_reader::CSS} {social_reader_post::CSS} }
                style { {social_directory::CSS} {social_ask::CSS} {social_join::CSS} {social_invites::CSS} {social_leave::CSS} }
                style { {social_add::CSS} {social_account::CSS} {social_profile::CSS} }
                style { {social_writer::CSS} {social_drafts::CSS} {social_discard_ask::CSS} {social_writer_bar::CSS} {social_writer_article::CSS} {social_writer_memo::CSS} {social_writer_preview::CSS} }
                style { {list_bar::CSS} {list_order::CSS} {panel::CSS} {chooser::CSS} {category_picker::CSS} }
                style { {calendar_side::CSS} {calendar_view::CSS} {calendar_month::CSS} {event_pane::CSS} {event_notes::CSS} {calendar_pane::CSS} {event_editor::CSS} {notices_settings::CSS} {general_settings::CSS} }
                {label_edit::label_dialog(__scope, state)}
                {label_new::new_label_dialog(__scope, state)}
                {trash_ask::trash_ask(__scope, state)}
                {add_account::add_account_dialog(__scope, state)}
                {sign_in_again::sign_in_again_dialog(__scope, state)}
                {social_add::social_add_dialog(__scope, state)}
                {social_profile::social_profile_dialog(__scope, state)}
                {social_join::social_join_dialog(__scope, state)}
                {social_lightbox::social_lightbox(__scope, state)}
                {compose::compose_dialog(__scope, state)}
                {general_settings::came_back(__scope, state)}
                div { class: "window-body",
                    {rail::rail(__scope, state)}
                    if state.view.get() == View::Mail {
                        div { class: "panes",
                            {sidebar::sidebar(__scope, state)}
                            {splitter::splitter(__scope, state, splitter::Pane::Sidebar)}
                            {list::thread_list(__scope, state)}
                            {splitter::splitter(__scope, state, splitter::Pane::List)}
                            // The view panel stands where the reader does, so
                            // the list beside it shows the view as changed.
                            if state.view_edit.get().is_some() {
                                {view_panel::view_panel(__scope, state)}
                            } else {
                                {reader::reader(__scope, state)}
                            }
                        }
                    } else if state.view.get() == View::Calendar {
                        div { class: "panes",
                            {calendar_side::calendar_sidebar(__scope, state)}
                            {splitter::splitter(__scope, state, splitter::Pane::Sidebar)}
                            {calendar_view::calendar_view(__scope, state)}
                            {event_pane::event_pane(__scope, state)}
                        }
                    } else if state.view.get() == View::Social {
                        {social::social(__scope, state)}
                    } else {
                        {settings::settings(__scope, state)}
                    }
                }
                {leave_event::leave_event(__scope, state)}
                {event_delete::event_delete(__scope, state)}
                {calendar_pane_asks::calendar_pane_asks(__scope, state)}
                {quit_dialog::quit_dialog(__scope, state)}
            }
        }
        }
    };
    keys::listen(window.clone(), state);
    window
}

/// The title bar's own part: the mode's search in the middle of the window
/// (search.rs), and on the right an update waiting and anything that went wrong. Write is in
/// the bar over the list (list_bar.rs).
#[component]
fn title_status(state: State) -> NodeHandle {
    rsx! {
        div { class: "title-parts",
        div { class: "title-status",
            {about::update_pill(__scope, state)}
            for error in state.error.shown() {
                div { key: error.text.clone(), class: "header-error", {error.text.clone()} }
            }
        }
        {search::title_center(__scope, state)}
        }
    }
}
