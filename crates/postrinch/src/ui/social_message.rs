//! One message in a stream or thread, after the Social mockup: the
//! author's face and name (left out when it goes on their run), the time,
//! the body, its reactions, "N replies", and the toolbar that shows on
//! hover (☺ react, ↩ reply in a thread, ✎ edit, ⋯ more). In a stream that
//! shows replies at their own time a reply quotes what it answers
//! (ui/social_quote.rs), ↩ replies in the stream's composer and ☰ opens
//! the thread. The person's own
//! message shows faded until its provider has it. An article shows as a
//! card, and a memo with a line, that open it in the reader
//! (ui/social_post_card.rs).

use std::cell::OnceCell;
use std::rc::Rc;

use postrinch_commands::SocialItem;
use postrinch_model::name_for_window;
use rinch::prelude::*;
use rinch::untracked;

use crate::social_compose::Composer;
use crate::social_media::Media;
use crate::social_post::PostKind;
use crate::social_post_row::PostRow;
use crate::social_stream::{MessageAt, OpenMenu};
use crate::social_stream_shown::{
    QUICK_REACTIONS, Shown, author_names, edit_until, face_color, initial, is_mine, may_delete,
    may_ever_edit, pending_line, reaction_text, refused_change, replies_line, time_of, when_of,
};
use crate::state::State;
use crate::ui::social_media;
use crate::ui::social_post_card::{article_card, memo_opener};
use crate::ui::social_quote::quote_line;

/// Where a message is shown, which changes what it offers.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Context {
    /// Whether the place takes reactions.
    pub may_react: bool,
    /// Whether the person may delete others' messages there (§5.2
    /// `moderate`).
    pub may_moderate: bool,
    /// Whether it is in a private conversation, where people are called by
    /// their names and the person's own messages say "You".
    pub private: bool,
    /// Whether it is in the thread pane, where ↩ and "N replies" have no
    /// thread to open.
    pub in_thread: bool,
    /// Whether ✎ is offered: only where a composer is there to edit in.
    pub may_edit: bool,
    /// Whether it is in a stream that shows replies at their own time:
    /// a reply quotes what it answers, ↩ replies in the stream's composer
    /// and ☰ opens the thread.
    pub inline: bool,
}

#[component]
pub fn social_message(
    state: State,
    shown: Shown,
    cont: bool,
    // The time as shown; `None` for the time alone under its day.
    when: Option<String>,
    composer: Composer,
    context: Context,
) -> NodeHandle {
    let item = shown.item.clone();
    let m = item.message.clone();
    // Its menus are its own in each pane it shows in.
    let key = format!("{}|{}|{}|{}", m.account, m.place, m.id, context.in_thread);
    // Offered until the provider stops taking edits, and gone then; not
    // while its account is signed out, as its composer is not there.
    let editable = {
        let windows = state.social.edit_windows;
        let ever = may_ever_edit(&item);
        let until = edit_until(&m);
        let account = m.account.clone();
        Memo::new(move || {
            context.may_edit && ever && windows.open(until) && state.message_off(&account).is_none()
        })
    };
    let (handle, address) = author_names(&m.author);
    let (handle, address) = (name_for_window(&handle), name_for_window(&address));
    let own = context.private && is_mine(&m);
    let name = {
        let (account, author) = (m.account.clone(), m.author.clone());
        Memo::new(move || match (own, context.private) {
            (true, _) => "You".to_owned(),
            (false, true) => state.person_name(&account, &author),
            (false, false) => handle.clone(),
        })
    };
    // Whose "You" is needs no address.
    let address = if own { String::new() } else { address };
    let time = when.unwrap_or_else(|| time_of(m.created, crate::dates::now().time_zone()));
    let mut class = String::from("smsg");
    if cont {
        class.push_str(" cont");
    }
    if own {
        class.push_str(" own");
    }
    if !item.posted || item.pending.as_ref().is_some_and(|p| !p.refused) {
        class.push_str(" sending");
    }
    // A reply the stream shows by itself sits in, under where it is.
    let apart = item.apart && !context.in_thread && !context.inline;
    if apart {
        class.push_str(" apart");
    }
    let above = if context.inline && !context.in_thread {
        quote_line(__scope, state, item.clone(), context.private)
    } else if apart {
        let item = item.clone();
        Some(rsx! {
            button { class: "smsg-above link", title: "Open the thread",
                onclick: move || state.open_social_thread(&item),
                "\u{21a9} in a thread further back"
            }
        })
    } else {
        shown.answering.clone().map(|name| {
            let line = format!("\u{21a9} to {name}");
            rsx! { div { class: "smsg-above", {line} } }
        })
    };
    let (face_style, face_letter) = (
        format!("background: {}", face_color(&m.author)),
        initial(&m.author),
    );
    let face = rsx! { span { class: "smsg-av", style: face_style, {face_letter} } };
    let who = (!cont).then(|| {
        let place = shown
            .place
            .clone()
            .map(|p| rsx! { span { class: "smsg-place", {p} } });
        let (address, time) = (address.clone(), time.clone());
        rsx! {
            div { class: "smsg-who",
                b { {move || name.get()} }
                span { class: "smsg-h", {address} }
                {place}
                span { class: "smsg-time", {time} }
            }
        }
    });
    let full: Rc<dyn Fn(&Media)> = {
        let (all, item, place) = (shown.media.clone(), item.clone(), shown.place.clone());
        Rc::new(move |media| {
            let caption = caption(state, &name.get(), place.clone(), &item);
            social_media::show_full(state, &all, media, caption);
        })
    };
    let post = PostRow::of(&shown);
    let article = post.as_ref().is_some_and(|p| p.kind == PostKind::Article);
    let body = if m.deleted {
        rsx! { div { class: "smsg-gone", "This message was deleted." } }
    } else if let Some(row) = post.clone().filter(|_| article) {
        article_card(__scope, state, row, MessageAt::of(&item), full.clone())
    } else if shown.html.trim().is_empty() {
        // Only a file or picture: no text, so no bubble.
        rsx! { span {} }
    } else {
        let html = shown.html.clone();
        let full = full.clone();
        let media = shown.media.clone();
        let onlink = move |href: String| follow(&href, &media, &*full);
        rsx! {
            div { class: "smsg-body",
                // The cleaner leaves no class or style of the author's, so
                // only our own rules reach it.
                HtmlView { html: html, app_styles: true, onlink: onlink }
            }
        }
    };
    // An article's pictures and files are in the reader.
    let media = (!shown.media.is_empty() && !article).then(|| {
        social_media::social_media(__scope, state, shown.media.clone(), full, context.in_thread)
    });
    let opener = post
        .filter(|p| p.kind == PostKind::Memo)
        .map(|_| memo_opener(__scope, state, MessageAt::of(&item)));
    let pending = pending_line(&item).map(|line| rsx! { div { class: "smsg-pending", {line} } });
    let reacts: Vec<NodeHandle> = m
        .reactions
        .iter()
        .map(|r| {
            let (item, k) = (item.clone(), r.key.clone());
            let class = if r.mine {
                "smsg-react mine"
            } else {
                "smsg-react"
            };
            let text = reaction_text(r);
            let on = context.may_react && item.posted;
            rsx! {
                button { class: class, disabled: !on,
                    onclick: move || if on { state.react_social(&item, &k) },
                    {text}
                }
            }
        })
        .collect();
    let reacts = (!reacts.is_empty()).then(|| rsx! { div { class: "smsg-reacts", {reacts} } });
    let replies = replies_line(item.replies)
        .filter(|_| !context.in_thread)
        .map(|line| {
            let item = item.clone();
            rsx! {
                button { class: "smsg-replies", onclick: move || state.open_social_thread(&item), {line} }
            }
        });
    let tools = tools(
        __scope,
        state,
        shown.clone(),
        key.clone(),
        editable,
        composer,
        context,
    );
    rsx! {
        div { class: class,
            {face}
            div { class: "smsg-main",
                {above}
                {who}
                {body}
                {media}
                {opener}
                {pending}
                {reacts}
                {replies}
            }
            {tools}
        }
    }
}

/// A link in a message is clicked: the web's opens in the browser, and one
/// to a picture the message carries shows it. A file it carries is opened
/// from its card, which says what it is, whatever the link's text does.
fn follow(href: &str, media: &[Media], full: &dyn Fn(&Media)) {
    let Some(id) = href.strip_prefix("attachment:") else {
        return crate::links::open(href);
    };
    let named = |m: &&Media| m.posted().is_some_and(|p| p.media.id == id);
    if let Some(media) = media.iter().find(named) {
        full(media);
    }
}

/// What is said under a picture of `item` shown full size: "Mira ·
/// # general · Yesterday 16:02".
fn caption(state: State, name: &str, place: Option<String>, item: &SocialItem) -> String {
    let place = place.or_else(|| {
        let places = untracked(|| state.social.places.get());
        crate::social_stream_load::place_of(&places.1, item)
    });
    let when = when_of(item.message.created, &crate::dates::now());
    [Some(name.to_owned()), place, Some(when)]
        .into_iter()
        .flatten()
        .filter(|said| !said.is_empty())
        .collect::<Vec<_>>()
        .join(" \u{b7} ")
}

/// The toolbar shown on hover, and the menu one of its buttons opened.
#[component]
fn tools(
    state: State,
    shown: Shown,
    key: String,
    editable: Memo<bool>,
    composer: Composer,
    context: Context,
) -> NodeHandle {
    let item = shown.item.clone();
    let m = &item.message;
    let refused = refused_change(&item).is_some();
    if m.deleted && !refused {
        return rsx! { span {} };
    }
    let posted = item.posted && !m.deleted;
    let open_menu = {
        let key = key.clone();
        Memo::new(move || state.social.stream.menu.get().filter(|menu| menu.of == key))
    };
    // The list cuts off what passes its edge, so a menu opens on the side
    // of the toolbar with room for it.
    let bar: Rc<OnceCell<NodeHandle>> = Rc::default();
    let toggle_bar = bar.clone();
    let toggle = move |key: String, react: bool| {
        let room = toggle_bar.get().and_then(room_around);
        let above = room.is_some_and(|(over, under)| opens_above(over, under));
        state.social.stream.menu.update(|open| {
            *open = match open {
                Some(menu) if menu.of == key && menu.react == react => None,
                _ => Some(OpenMenu {
                    of: key,
                    react,
                    above,
                }),
            };
        });
    };
    let react_button = (posted && context.may_react).then(|| {
        let (key, toggle) = (key.clone(), toggle.clone());
        rsx! { button { class: "smsg-tool", title: "React", onclick: move || toggle(key.clone(), true), "\u{263a}" } }
    });
    let reply_button = (posted && !context.in_thread).then(|| {
        let item = item.clone();
        if context.inline {
            let at = MessageAt::of(&item);
            rsx! { button { class: "smsg-tool", title: "Reply", onclick: move || composer.reply_to(&at), "\u{21a9}" } }
        } else {
            rsx! { button { class: "smsg-tool", title: "Reply in thread", onclick: move || state.open_social_thread(&item), "\u{21a9}" } }
        }
    });
    let thread_button = (posted && context.inline && !context.in_thread).then(|| {
        let item = item.clone();
        rsx! { button { class: "smsg-tool", title: "Open thread", onclick: move || state.open_social_thread(&item), "\u{2630}" } }
    });
    let more_key = key.clone();
    let edit_item = item.clone();
    let pick_item = item.clone();
    let unread_item = item.clone();
    let delete_item = item.clone();
    let give_up_item = item.clone();
    let mine = is_mine(m);
    let deletable = may_delete(&item, context.may_moderate);
    let tools = rsx! {
        div {
            class: {move || match open_menu.get() {
                None => "smsg-tools",
                Some(menu) if menu.above => "smsg-tools open above",
                Some(_) => "smsg-tools open",
            }},
            {react_button}
            {reply_button}
            {thread_button}
            if editable.get() {
                button { class: "smsg-tool", title: "Edit",
                    onclick: {
                        let item = edit_item.clone();
                        move || state.edit_social(composer, &item)
                    },
                    "\u{270e}"
                }
            }
            button { class: "smsg-tool", title: "More", onclick: move || toggle(more_key.clone(), false), "\u{22ef}" }
            // A click anywhere else closes it.
            if open_menu.get().is_some() {
                div { class: "smsg-away", onclick: move || state.social.stream.menu.set(None) }
            }
            if open_menu.get().is_some_and(|menu| menu.react) {
                div { class: "smsg-menu picks",
                    for emoji in QUICK_REACTIONS {
                        button { key: emoji, class: "smsg-pick",
                            onclick: {
                                let item = pick_item.clone();
                                move || state.react_social(&item, emoji)
                            },
                            {emoji}
                        }
                    }
                }
            }
            if open_menu.get().is_some_and(|menu| !menu.react) {
                div { class: "smsg-menu",
                    if posted && !mine {
                        button { class: "smsg-menu-item", onclick: {
                            let item = unread_item.clone();
                            move || state.mark_social_unread(&item)
                        }, "Mark unread" }
                    }
                    if refused {
                        button { class: "smsg-menu-item", onclick: {
                            let item = give_up_item.clone();
                            move || state.give_up_social(&item)
                        }, "Give up" }
                    }
                    if deletable {
                        button { class: "smsg-menu-item red", onclick: {
                            let item = delete_item.clone();
                            move || state.ask_delete_social(&item)
                        }, "Delete\u{2026}" }
                    }
                }
            }
        }
    };
    // Set once: a toolbar is built once.
    let _ = bar.set(tools.clone());
    tools
}

/// The lists messages scroll in.
pub const LISTS: [&str; 3] = ["sstream-scroll", "sthread-scroll", "spost-scroll"];

/// The height a menu may come to, in pixels: "Mark unread", "Give up" and
/// "Delete…", its padding and the gap to its toolbar.
const MENU_HEIGHT: f32 = 120.0;

/// Whether a menu opens above its toolbar, for the room `over` and `under`
/// it: below, unless it would be cut off there and above has more.
fn opens_above(over: f32, under: f32) -> bool {
    under < MENU_HEIGHT && over > under
}

/// The room over and under a toolbar in the list it is in.
fn room_around(bar: &NodeHandle) -> Option<(f32, f32)> {
    let mut list = bar.parent_node()?;
    while !list
        .get_attribute("class")
        .is_some_and(|c| c.split(' ').any(|c| LISTS.contains(&c)))
    {
        list = list.parent_node()?;
    }
    let (bar, list) = (bar.bounding_rect()?, list.bounding_rect()?);
    Some((bar.y - list.y, list.y + list.height - (bar.y + bar.height)))
}

pub const CSS: &str = r#"
.smsg { display: grid; grid-template-columns: 40px 1fr; gap: 8px; padding: 5px 8px; border-radius: 6px; position: relative; }
.smsg:hover { background: var(--row-hover); }
.smsg:hover .smsg-tools, .smsg-tools.open { display: flex; }
.smsg.cont { padding-top: 0; }
.smsg.cont > .smsg-av { visibility: hidden; height: 0; }
.smsg.sending .smsg-main { opacity: .6; }
.smsg-av { width: 34px; height: 34px; border-radius: 50%; color: #fff; font-weight: 700; font-size: 13px; display: flex; align-items: center; justify-content: center; }
.smsg-main { min-width: 0; }
.smsg-who { display: flex; flex-wrap: wrap; align-items: baseline; column-gap: 6px; font-size: 13px; }
.smsg-who b { font-weight: 600; }
.smsg-h { color: var(--faint); }
.smsg-place { flex: none; white-space: nowrap; font-size: 11.5px; color: var(--ink-2); background: var(--hover); border-radius: 9px; padding: 0 7px; }
.smsg-time { white-space: nowrap; color: var(--faint); font-size: 12px; }
.smsg-body { font-size: 14px; line-height: 1.45; }
.smsg.own .smsg-body { background: var(--accent-tint); border-radius: 8px; padding: 5px 10px; width: fit-content; max-width: 100%; }
.smsg-body .ofscp-mention { background: var(--mark); border-radius: 3px; padding: 0 2px; }
.smsg-body code { font-family: "IBM Plex Mono", ui-monospace, monospace; font-size: 12.5px; background: var(--hover); padding: 1px 4px; border-radius: 4px; }
.smsg-body p, .smsg-body ul, .smsg-body ol, .smsg-body blockquote, .smsg-body pre, .smsg-body table { margin: 0 0 6px; }
.smsg-body :is(p, ul, ol, blockquote, pre, table, div):last-child { margin-bottom: 0; }
.smsg-body ul, .smsg-body ol { padding-left: 22px; }
.smsg-body h1, .smsg-body h2, .smsg-body h3, .smsg-body h4, .smsg-body h5, .smsg-body h6 { margin: 4px 0; font-size: 15px; font-weight: 600; line-height: 1.35; }
.smsg-body blockquote { border-left: 3px solid var(--line); padding: 0 0 0 10px; color: var(--ink-2); }
.smsg-body pre { background: var(--hover); border-radius: 6px; padding: 8px 10px; overflow-x: auto; }
.smsg-body pre code { background: none; padding: 0; }
.smsg-body a { color: var(--accent); }
.smsg-gone { font-size: 13px; color: var(--faint); font-style: italic; }
.smsg-edited { color: var(--faint); font-size: 12px; }
.smsg-pending { font-size: 12px; color: var(--muted); margin-top: 2px; }
.smsg-reacts { display: flex; gap: 4px; margin-top: 4px; flex-wrap: wrap; }
.smsg-react { border: 1px solid var(--line); border-radius: 10px; padding: 0 7px; font-size: 12px; background: var(--surface); color: var(--ink); cursor: pointer; }
.smsg-react.mine { border-color: var(--accent); background: var(--accent-tint); color: var(--accent-ink); }
.smsg-react[disabled] { cursor: default; }
.smsg.apart { margin-left: 28px; }
.smsg-above { display: block; border: none; background: none; padding: 0; margin-bottom: 1px; font-size: 12px; color: var(--muted); text-align: left; }
.smsg-above.link { cursor: pointer; }
.smsg-above.link:hover { color: var(--accent); }
.smsg-quote { display: flex; align-items: center; gap: 6px; min-width: 0; width: 100%; overflow: hidden; white-space: nowrap; border: none; background: none; padding: 0; margin: 1px 0 2px; font-size: 12px; color: var(--muted); text-align: left; cursor: pointer; }
.smsg-quote b { font-weight: 600; color: var(--ink-2); }
.smsg-quote-text { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; border-left: 2px solid var(--field); padding-left: 6px; color: var(--ink-2); }
.smsg-quote:hover, .smsg-quote:hover b, .smsg-quote:hover .smsg-quote-text { color: var(--accent); }
.smsg-replies { margin-top: 4px; border: none; background: none; padding: 0; font-size: 12.5px; color: var(--accent); font-weight: 600; cursor: pointer; }
.smsg-tools { position: absolute; right: 8px; top: -10px; display: none; gap: 2px; background: var(--surface); border: 1px solid var(--line); border-radius: 6px; padding: 2px; box-shadow: 0 2px 6px rgba(0,0,0,.08); z-index: 2; }
.smsg-tool { width: 26px; height: 24px; display: flex; align-items: center; justify-content: center; border: none; border-radius: 4px; background: none; font-size: 13px; color: var(--ink-2); cursor: pointer; }
.smsg-tool:hover { background: var(--hover); }
.smsg-tools.open { z-index: 4; }
.smsg-away { position: fixed; left: 0; top: 0; right: 0; bottom: 0; }
.smsg-menu { position: absolute; right: 0; top: 28px; display: flex; flex-direction: column; min-width: 150px; background: var(--surface); border: 1px solid var(--line); border-radius: 8px; padding: 4px; box-shadow: 0 6px 18px rgba(0,0,0,.12); z-index: 3; }
.smsg-tools.above .smsg-menu { top: auto; bottom: 28px; }
.smsg-menu.picks { flex-direction: row; min-width: 0; }
.smsg-pick { width: 30px; height: 30px; border: none; border-radius: 6px; background: none; font-size: 16px; cursor: pointer; }
.smsg-pick:hover { background: var(--hover); }
.smsg-menu-item { border: none; background: none; text-align: left; padding: 6px 10px; border-radius: 5px; font-size: 13px; color: var(--ink); cursor: pointer; }
.smsg-menu-item:hover { background: var(--hover); }
.smsg-menu-item.red { color: var(--trouble); }
"#;

#[cfg(test)]
#[path = "social_message_tests.rs"]
mod tests;
