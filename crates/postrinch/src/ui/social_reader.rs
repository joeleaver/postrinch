//! The post reader in Social's main area (social_reader.rs says how a post
//! is opened): its kind and place with ✕, the post whole
//! (ui/social_reader_post.rs), its reactions, "N replies", and the replies.
//! Shown in the right pane, where a thread opens beside a stream, for a
//! post opened from a stream or from a list.

use postrinch_commands::SocialItem;
use rinch::prelude::*;

use crate::social_reader::LoadedPost;
use crate::social_stream_shown::{
    QUICK_REACTIONS, hash, item_key, reaction_text, read_aside, replies_line,
};
use crate::state::State;
use crate::ui::social_message::{Context, social_message};
use crate::ui::social_reader_post::post_view;

#[component]
pub fn social_post_pane(state: State) -> NodeHandle {
    let reader = state.social.reader;
    let shown = Memo::new(move || reader.shown());
    let loading = Memo::new(move || reader.open.get().is_some() && shown.get().is_none());
    let head = Memo::new(move || {
        let loaded = shown.get();
        let kind = loaded
            .as_ref()
            .and_then(|l| l.post.as_ref())
            .map(|p| p.kind.name());
        let place = loaded.map(|l| crate::social_stream_load::place_label(&l.place));
        (kind.unwrap_or("Post"), place.unwrap_or_default())
    });
    let post = Memo::new(move || shown.get().map(|l| post_key(&l)));
    // Not whether it is read, which showing it changes.
    let root = Memo::new(move || shown.get().map(|l| (read_aside(l.root), l.place.may_react)));
    let replies = Memo::new(move || {
        let Some(loaded) = shown.get() else {
            return Vec::new();
        };
        let context = context_of(&loaded);
        loaded
            .replies
            .into_iter()
            .map(|r| (r, context))
            .collect::<Vec<_>>()
    });
    let composer = state.social.stream.thread_composer;
    rsx! {
        div { class: "spost-pane",
            div { class: "sthread-head",
                h2 { {move || head.get().0}
                    span { class: "sthread-sub", {move || head.get().1} }
                }
                button { class: "sthread-close", title: "Close the post", onclick: move || state.close_social_post(), "\u{2715}" }
            }
            div { class: "spost-scroll",
                onscroll: move |_: ScrollEvent| state.social.pictures.look_soon(),
                if loading.get() {
                    div { class: "spost-loading", "Loading\u{2026}" }
                }
                for (key, loaded) in post.get() {
                    div { key: key, {post_or_gone(__scope, state, loaded.clone())} }
                }
                for (item, may_react) in root.get() {
                    div { key: format!("{}|{may_react}", item_key(item)),
                        {reactions(__scope, state, item.clone(), may_react)}
                    }
                }
                for line in replies_line(replies.get().len()) {
                    div { key: line.clone(), class: "sday", {line.clone()} }
                }
                for (reply, context) in replies.get() {
                    div { key: format!("{}|{}|{}", reply.key(), context.may_react, context.may_moderate),
                        {social_message(__scope, state, reply.clone(), false, None, composer, context)}
                    }
                }
            }
        }
    }
}

/// How the replies under `loaded` are shown: in a channel's thread, with
/// what its place lets the person do.
fn context_of(loaded: &LoadedPost) -> Context {
    Context {
        may_react: loaded.place.may_react,
        may_moderate: loaded.place.may_moderate,
        private: false,
        in_thread: true,
        // ✎ edits in a composer, which the reader has not yet.
        may_edit: false,
    }
}

/// The post, or that it was deleted.
#[component]
fn post_or_gone(state: State, loaded: LoadedPost) -> NodeHandle {
    match loaded.post {
        Some(post) => post_view(__scope, state, post),
        None => rsx! { div { class: "smsg-gone", "This post was deleted." } },
    }
}

/// What changes whenever the post as shown does, with the post.
fn post_key(loaded: &LoadedPost) -> (String, LoadedPost) {
    let key = hash(&format!("{:?}", loaded.post)).to_string();
    (key, loaded.clone())
}

/// The post's reactions, each a button that adds or takes back the
/// person's, and ☺ to add one of the quick ones.
#[component]
fn reactions(state: State, item: SocialItem, may_react: bool) -> NodeHandle {
    let on = may_react && item.posted && !item.message.deleted;
    let picking = Signal::new(false);
    let chips: Vec<NodeHandle> = item
        .message
        .reactions
        .iter()
        .map(|r| {
            let (item, key) = (item.clone(), r.key.clone());
            let class = if r.mine {
                "smsg-react mine"
            } else {
                "smsg-react"
            };
            rsx! {
                button { class: class, disabled: !on,
                    onclick: move || if on { state.react_social(&item, &key) },
                    {reaction_text(r)}
                }
            }
        })
        .collect();
    let add = on.then(|| {
        let picks: Vec<NodeHandle> = QUICK_REACTIONS
            .iter()
            .map(|emoji| {
                let item = item.clone();
                rsx! {
                    button { class: "smsg-pick",
                        onclick: move || {
                            picking.set(false);
                            state.react_social(&item, emoji);
                        },
                        {*emoji}
                    }
                }
            })
            .collect();
        rsx! {
            span { class: "spost-react-add",
                button { class: "smsg-react", title: "React", onclick: move || picking.update(|p| *p = !*p), "\u{263a}" }
                div { class: "spost-picks", style: {move || if picking.get() { "" } else { "display: none" }}, {picks} }
            }
        }
    });
    rsx! { div { class: "smsg-reacts spost-reacts", {chips} {add} } }
}

pub const CSS: &str = r#"
.spost-pane { position: relative; flex: 1.25 1 0; min-width: 380px; display: flex; flex-direction: column; min-height: 0; border-left: 1px solid var(--line); background: var(--surface); }
.spost-scroll { flex: 1; min-height: 0; overflow-y: auto; padding: 20px 26px; }
.spost-loading { color: var(--muted); font-size: 13px; }
.spost-reacts { margin: 14px auto 0; max-width: 720px; align-items: center; }
.spost-react-add { position: relative; display: inline-flex; }
.spost-picks { position: absolute; left: 0; top: 26px; display: flex; background: var(--surface); border: 1px solid var(--line); border-radius: 8px; padding: 4px; box-shadow: 0 6px 18px rgba(0,0,0,.12); z-index: 3; }
.spost-scroll > div > .sday, .spost-scroll > .sday { max-width: 720px; margin-left: auto; margin-right: auto; }
"#;

#[cfg(test)]
#[path = "social_reader_tests.rs"]
mod tests;
