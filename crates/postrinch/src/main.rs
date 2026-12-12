//! Postrinch: an agent-first desktop mail client.

// A window program on Windows: started from the Start menu or a shortcut it
// opens no console beside its window. Started from a terminal, it prints
// there (`attach_parent_console`).
#![cfg_attr(windows, windows_subsystem = "windows")]

mod actions;
mod add_account;
mod add_account_flow;
mod add_account_import;
mod add_account_run;
mod add_account_run_end;
mod add_account_runs;
mod agents;
mod appearance;
mod attachments;
mod calendar_delete;
mod calendar_drag;
mod calendar_edit;
mod calendar_layout;
mod calendar_leave;
mod calendar_panel;
mod calendar_proposals;
mod calendar_shares;
mod calendar_ui;
mod call_act;
mod call_away;
mod call_join;
#[cfg(test)]
mod call_join_fake;
mod call_line;
mod call_own;
mod call_ready;
mod call_ready_devices;
mod call_rejoin;
mod call_share;
mod call_stage;
mod call_started;
#[cfg(test)]
mod call_test_views;
mod call_ui;
mod call_words;
mod changes;
mod closing;
mod conversations;
mod dates;
mod edit_saves;
mod fonts;
mod imap_folders;
mod imap_settings_run;
mod import_thunderbird;
mod instance;
mod invitations;
mod links;
mod list_shown;
mod loader;
mod mark_of_web;
mod menus;
mod notice_board;
mod notice_gone;
mod notice_object;
mod notices;
mod notify;
mod off_window;
mod picking;
mod picking_ui;
mod pictures;
mod reading;
mod recent;
mod recipient_line;
mod remote_line;
mod remote_mail;
mod remote_search;
mod rule_draft;
#[cfg(test)]
mod rule_field_ink_tests;
#[cfg(test)]
mod rule_field_tests;
mod rule_run_now;
mod rules;
mod rules_ui;
mod save_soon;
mod search_ready;
mod signals;
mod social_accounts;
mod social_actions;
mod social_add;
mod social_add_flow;
mod social_ask;
mod social_avatars;
mod social_call;
mod social_compose;
mod social_compose_draft;
mod social_compose_held;
mod social_compose_join;
mod social_compose_reply;
mod social_compose_upload;
mod social_crop;
mod social_directory;
mod social_draft_uploads;
mod social_drafts;
mod social_drafts_open;
mod social_edit;
mod social_edit_window;
mod social_engine;
mod social_faces;
mod social_files;
mod social_invites;
mod social_invites_shown;
mod social_join;
mod social_keep;
mod social_leave;
mod social_lightbox;
mod social_list;
mod social_list_row;
mod social_load;
mod social_marks;
mod social_media;
mod social_media_decode;
mod social_media_fetch;
mod social_media_sent;
mod social_media_turn;
mod social_messages;
mod social_new_message;
mod social_new_message_offers;
mod social_notify;
mod social_paste;
mod social_people;
mod social_pictures;
mod social_post;
mod social_post_draft;
mod social_post_row;
mod social_profile;
mod social_proposals;
mod social_reader;
mod social_reader_load;
mod social_said;
mod social_send;
mod social_shown;
mod social_stream;
mod social_stream_jump;
mod social_stream_load;
mod social_stream_older;
mod social_stream_post;
mod social_stream_reach;
mod social_stream_shown;
#[cfg(test)]
mod social_test_world;
mod social_thread_start;
mod social_ui;
mod social_upload_heard;
mod social_video;
mod social_write;
mod social_writer;
mod social_writer_body;
mod social_writer_draft;
mod social_writer_edit;
mod social_writer_files;
mod social_writer_pictures;
mod social_writer_places;
mod social_writer_posted;
mod social_writer_preview;
mod spelling;
mod state;
mod state_load;
mod sync;
mod sync_start;
mod tidy;
mod tray;
mod ui;
mod undo;
mod update;
mod video_library;
mod video_player;
mod view_edit;
mod views;
mod writing;

use std::process::ExitCode;

use postrinch_store::Store;
use rinch::prelude::*;
use tracing_subscriber::prelude::*;

fn main() -> ExitCode {
    // Before any thread: libmpv needs numbers written with a point.
    video_library::numeric_locale_c();
    attach_parent_console();
    // Before anything else: a window restarted into an update waits here
    // for the one it replaces to let go of the store.
    let waited = postrinch_update::at_start();
    // Notices name the app as the desktop shows it.
    rinch::notification::set_app_name("Postrinch");
    match std::env::args().nth(1).as_deref() {
        Some("--install") => {
            return match update::install() {
                Ok(said) => {
                    println!("{said}");
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("postrinch: cannot install: {e}");
                    ExitCode::FAILURE
                }
            };
        }
        #[cfg(windows)]
        Some("--uninstall") => {
            let quiet = std::env::args().nth(2).as_deref() == Some("--quiet");
            return update::uninstall(quiet);
        }
        #[cfg(not(windows))]
        Some("--uninstall") => {
            eprintln!(
                "postrinch: --uninstall is what Windows' Apps & features runs; \
                 on this system Postrinch has no uninstaller yet"
            );
            return ExitCode::FAILURE;
        }
        Some("--version") => {
            println!("postrinch {}", postrinch_update::CURRENT);
            return ExitCode::SUCCESS;
        }
        _ => {}
    }
    // RUST_LOG or this default, never the mail protocols' raw lines
    // (postrinch-log says why).
    tracing_subscriber::registry()
        .with(
            tracing_subscriber::fmt::layer()
                .with_filter(postrinch_log::filter("postrinch=info,postrinch_sync=info")),
        )
        .init();
    if let Some(said) = waited {
        tracing::warn!("{said}");
    }
    let Some(data_dir) = Store::default_root() else {
        eprintln!("postrinch: this system has no data directory");
        return ExitCode::FAILURE;
    };
    let store = match Store::open(&data_dir) {
        Ok(store) => store,
        Err(e) => {
            // Postrinch runs already, perhaps closed to the tray: it shows
            // its window, which is what starting it is for.
            if instance::show_running(&data_dir) {
                return ExitCode::SUCCESS;
            }
            eprintln!(
                "postrinch: cannot open the store at {}: {e}",
                data_dir.display()
            );
            return ExitCode::FAILURE;
        }
    };
    upkeep(&store);
    let state = state::State::new();
    let shown = instance::listen(&data_dir, move |token, shown| {
        rinch::run_on_main_thread(move || {
            state.bring_forward_with(token);
            // One that stopped waiting is not told.
            let _ = shown.send(());
        });
    });
    if let Err(e) = shown {
        tracing::warn!("a second start cannot show this window: {e}");
    }
    let window = WindowProps {
        title: "Postrinch".into(),
        width: 1440,
        height: 900,
        borderless: true,
        // Transparent, so the window's rounded corners show the desktop.
        transparent: true,
        menu_in_titlebar: true,
        app_id: Some("postrinch".into()),
        on_close_requested: Some(std::sync::Arc::new(move || state.close_requested())),
        icon: Some(include_bytes!("../assets/icons/postrinch-256.png")),
        ..Default::default()
    };
    signals::quit_on_signals();
    App::new(move |scope| ui::app(scope, state, store))
        .window_props(window)
        .fonts(fonts::FONTS)
        .theme(fonts::theme())
        .spellcheck(spelling::config())
        .menu(menus::menus(state))
        .run();
    // Quitting closes to nothing, not to the tray: a call one is in is
    // left at the host, so the others see one leave.
    call_join::leave_on_quit();
    ExitCode::SUCCESS
}

/// Windows: borrow the console of the terminal this was started from, if it
/// was, so `--install`, `--version`, a store that cannot open and the log
/// print there. The shell does not wait for a window program, so its prompt
/// comes back at once and the log follows it. A window program has no console of its
/// own; started any other way there is none to borrow, and nothing prints.
/// Output already sent somewhere (`postrinch --version > file`, a pipe) has
/// handles of its own, which are kept.
#[cfg(windows)]
fn attach_parent_console() {
    use windows_sys::Win32::System::Console::{
        ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_ERROR_HANDLE, STD_OUTPUT_HANDLE,
    };
    // SAFETY: no pointers in; a handle is only compared, never used.
    unsafe {
        let unset = |which| {
            let handle = GetStdHandle(which);
            handle.is_null() || handle == windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE
        };
        if unset(STD_OUTPUT_HANDLE) && unset(STD_ERROR_HANDLE) {
            // Failing (no parent console) leaves things as they were.
            AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
}

#[cfg(not(windows))]
fn attach_parent_console() {}

/// How new a file must be to be left by the collection at startup, though
/// nothing refers to it: whatever is writing it (a sync, a draft) stores
/// the file before what refers to it.
const GARBAGE_GRACE: std::time::Duration = std::time::Duration::from_secs(60 * 60);

/// The store's upkeep after it opens, on a thread of its own: the latest
/// activity of threads stored before threads kept it filled in, and who
/// answered each last (lists and searches are right meanwhile, only
/// slower), then the bodies of messages stored before format 6 kept once
/// (postrinch-store's bodies_once.rs), then the one full compaction its
/// files need after an engine upgrade or that one (upkeep.rs), then the one
/// split of raw messages stored whole that keeps their big attachments
/// apart, then the files nothing refers to any more: the raw messages of
/// mail deleted since.
fn upkeep(store: &Store) {
    let store = store.clone();
    let spawned = std::thread::Builder::new()
        .name("store-upkeep".into())
        .spawn(move || {
            match store.fill_thread_latest() {
                Ok(0) => {}
                Ok(n) => tracing::info!("kept the latest activity of {n} threads"),
                Err(e) => tracing::warn!("keeping threads' latest activity: {e}"),
            }
            let started = std::time::Instant::now();
            match store.fill_replied_last() {
                Ok(0) => {}
                Ok(n) => tracing::info!(
                    "kept who answered last for {n} threads in {:?}",
                    started.elapsed()
                ),
                Err(e) => tracing::warn!("keeping who answered threads last: {e}"),
            }
            // Before the compaction, which gives back what it frees.
            let started = std::time::Instant::now();
            match store.keep_bodies_once() {
                Ok(0) => {}
                Ok(n) => tracing::info!(
                    "kept the bodies of {n} messages once in {:?}",
                    started.elapsed()
                ),
                Err(e) => tracing::warn!("keeping messages' bodies once: {e}"),
            }
            let started = std::time::Instant::now();
            match store.compact_once() {
                Ok(false) => {}
                Ok(true) => tracing::info!("compacted the store in {:?}", started.elapsed()),
                Err(e) => tracing::warn!("compacting the store: {e}"),
            }
            let started = std::time::Instant::now();
            match store.split_raw_messages() {
                Ok(r) if r.split == 0 && r.unreadable == 0 => {}
                Ok(r) => tracing::info!(
                    "kept the attachments of {} messages apart in {:?}; {} could not be read",
                    r.split,
                    started.elapsed(),
                    r.unreadable
                ),
                Err(e) => tracing::warn!("keeping messages' attachments apart: {e}"),
            }
            match store.collect_garbage(GARBAGE_GRACE) {
                Ok(0) => {}
                Ok(n) => tracing::info!("deleted {n} files nothing refers to any more"),
                Err(e) => tracing::warn!("deleting files nothing refers to: {e}"),
            }
        });
    if let Err(e) = spawned {
        tracing::warn!("cannot look after the store: {e}");
    }
}
