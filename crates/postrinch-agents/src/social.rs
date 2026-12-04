//! Each Social call's answer ([`SocialCall`]), through the command layer
//! limited to the agent's accounts: to an agent, a social account it was
//! not given, and its places and views, do not exist.

use postrinch_commands::{Commands, SocialPage, SocialViewEntry};
use postrinch_store::PlaceRef;
use serde_json::{Value, json};

use crate::social_shape::{self as shape, cursor_of, cursor_text};
use crate::social_wire::SocialCall;
use crate::social_write as write;
use crate::views::say;

/// The most messages a page or search gives. Fewer than one is the
/// command layer's to refuse.
const MAX_LIMIT: usize = 100;

/// Run a Social call and shape its answer.
pub(crate) fn run(commands: &Commands, call: SocialCall, agent: &str) -> Result<Value, String> {
    match call {
        SocialCall::Accounts => {
            let accounts = commands.social_accounts().map_err(say)?;
            Ok(Value::Array(accounts.iter().map(shape::account).collect()))
        }
        SocialCall::Views => {
            let mut out = Vec::new();
            for entry in commands.social_views().map_err(say)? {
                let tally = commands.social_view_tally(&entry.view.id).map_err(say)?;
                out.push(crate::social_view_shape::read(&entry, &tally));
            }
            Ok(Value::Array(out))
        }
        SocialCall::Places => {
            let places = commands.social_places().map_err(say)?;
            Ok(Value::Array(places.iter().map(shape::place).collect()))
        }
        SocialCall::Conversations => {
            let conversations = commands.social_conversations().map_err(say)?;
            Ok(Value::Array(
                conversations.iter().map(shape::conversation).collect(),
            ))
        }
        SocialCall::Page {
            view,
            account,
            place,
            before,
            limit,
        } => {
            let before = before.as_deref().map(cursor_of).transpose()?;
            let limit = limit.min(MAX_LIMIT);
            let page = match (view, account, place) {
                (None, Some(account), Some(place)) => commands
                    .social_place_page(&account, &place, before.as_ref(), limit)
                    .map_err(say)?,
                (Some(view), account, place) => {
                    let id = view_id(commands, &view)?;
                    let tab = match (account, place) {
                        (Some(account), Some(id)) => Some(PlaceRef { account, id }),
                        (None, None) => None,
                        _ => return Err(both()),
                    };
                    commands
                        .social_view_page(&id, tab.as_ref(), before.as_ref(), limit)
                        .map_err(say)?
                }
                (None, None, None) => {
                    return Err("Name a `view`, or an `account` and its `place`.".into());
                }
                (None, _, _) => return Err(both()),
            };
            Ok(page_value(&page))
        }
        SocialCall::Thread {
            account,
            place,
            message,
        } => {
            let thread = commands
                .social_thread(&account, &place, &message)
                .map_err(say)?
                .ok_or_else(|| format!("That place has no message {message} here."))?;
            Ok(json!({
                "place": shape::place(&thread.place),
                "root": shape::item(&thread.root),
                "replies": thread.replies.iter().map(shape::item).collect::<Vec<_>>(),
            }))
        }
        SocialCall::Drafts => write::drafts(commands),
        SocialCall::SaveDraft {
            draft,
            account,
            place,
            reply_to,
            kind,
            title,
            body,
            tags,
            reason,
        } => write::save_draft(
            commands,
            write::Written {
                id: draft,
                account,
                place,
                reply_to,
                kind,
                title,
                body,
                tags,
                reason,
            },
            agent,
        ),
        SocialCall::DiscardDraft { draft } => write::discard_draft(commands, &draft, agent),
        SocialCall::MarkRead {
            account,
            place,
            up_to,
        } => write::mark_read(commands, &account, &place, up_to.as_deref()),
        SocialCall::SaveView { view, change } => {
            write::save_view(commands, view.as_deref(), &change)
        }
        SocialCall::DeleteView { view } => write::delete_view(commands, &view),
        SocialCall::Search { query, limit } => {
            let found = commands
                .search_social(&query, limit.min(MAX_LIMIT))
                .map_err(say)?;
            Ok(json!({
                "query": query,
                "messages": found.iter().map(shape::item).collect::<Vec<_>>(),
            }))
        }
    }
}

fn both() -> String {
    "A place is named by its `account` and its `place` together.".into()
}

fn page_value(page: &SocialPage) -> Value {
    json!({
        "messages": page.items.iter().map(shape::item).collect::<Vec<_>>(),
        "older": page.older.as_ref().map(cursor_text),
    })
}

/// The id of the view named by `name`: its id, or its name in any case.
pub(crate) fn view_id(commands: &Commands, name: &str) -> Result<String, String> {
    let views = commands.social_views().map_err(say)?;
    let found = |test: &dyn Fn(&SocialViewEntry) -> bool| {
        views.iter().find(|e| test(e)).map(|e| e.view.id.clone())
    };
    found(&|e| e.view.id == name)
        .or_else(|| found(&|e| e.view.name.eq_ignore_ascii_case(name.trim())))
        .ok_or_else(|| format!("There is no view {name:?}: list_social_views names them."))
}
