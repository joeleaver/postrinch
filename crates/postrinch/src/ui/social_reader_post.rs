//! A post shown whole, after the Social mockup's reader and the authoring
//! mockup's Preview: "Article · Synth Makers › ▤ blog", the title, the
//! byline (face, name, address, when, "N min read") with the tags, the
//! cover, the body with its pictures, videos and files in place, and what
//! the body doesn't place after it. The reader and Preview both show a
//! post with this, so Preview is what readers will see.

use std::rc::Rc;

use postrinch_model::name_for_window;
use rinch::prelude::*;

use crate::social_media::{Kind, Media};
use crate::social_post::{PostPiece, ShownPost};
use crate::social_stream_shown::{author_names, initial, when_of};
use crate::state::State;
use crate::ui::social_face::face;
use crate::ui::social_media::{show_full, social_media};

#[component]
pub fn post_view(state: State, post: ShownPost) -> NodeHandle {
    let post = Rc::new(post);
    let (handle, address) = author_names(&post.author);
    let (handle, address) = (name_for_window(&handle), name_for_window(&address));
    let when = post.created.map(|at| when_of(at, &crate::dates::now()));
    let full: Rc<dyn Fn(&Media)> = {
        let (post, name, when) = (post.clone(), handle.clone(), when.clone());
        Rc::new(move |media| {
            let caption = [Some(name.clone()), Some(post.place.clone()), when.clone()]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" \u{b7} ");
            show_full(state, &post.pictures(), media, caption);
        })
    };
    let kind = format!("{} \u{b7} {}", post.kind.name(), post.place);
    let title = post
        .title
        .clone()
        .map(|t| rsx! { h1 { class: "spost-title", {t} } });
    let byline = {
        let said = [
            Some(address),
            when,
            Some(format!("{} min read", post.minutes)),
        ]
        .into_iter()
        .flatten()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" \u{b7} ");
        let face = face(
            __scope,
            state,
            &post.author,
            initial(&post.author),
            "spost-av",
        );
        let tags: Vec<NodeHandle> = post
            .tags
            .iter()
            .map(|t| rsx! { span { class: "spost-tag", {t.clone()} } })
            .collect();
        rsx! {
            div { class: "spost-byline",
                {face}
                span { b { {handle} } " " span { class: "spost-said", {said} } }
                {tags}
            }
        }
    };
    let cover = post.cover.clone().map(|media| {
        rsx! { div { class: "spost-cover", {social_media(__scope, state, vec![media], full.clone(), true)} } }
    });
    let body: Vec<NodeHandle> = post
        .body
        .iter()
        .map(|piece| match piece {
            PostPiece::Html(html) => {
                let (post, full) = (post.clone(), full.clone());
                let onlink = move |href: String| follow(state, &href, &post, &*full);
                rsx! { div { class: "spost-text", HtmlView { html: html.clone(), app_styles: true, onlink: onlink } } }
            }
            PostPiece::Media { media, caption } => {
                let shown = social_media(__scope, state, vec![(**media).clone()], full.clone(), true);
                let caption = (!caption.is_empty())
                    .then(|| rsx! { div { class: "spost-caption", {caption.clone()} } });
                rsx! { div { class: "spost-media", {shown} {caption} } }
            }
        })
        .collect();
    let after = (!post.after.is_empty()).then(|| {
        rsx! { div { class: "spost-after", {social_media(__scope, state, post.after.clone(), full.clone(), true)} } }
    });
    rsx! {
        article { class: "spost",
            div { class: "spost-kind", {kind} }
            {title}
            {byline}
            {cover}
            div { class: "spost-body", {body} }
            {after}
        }
    }
}

/// A link in the post is clicked: the web's opens in the browser, one to
/// a picture the post carries shows it full size, and one to another of
/// its files opens it (or, for a program, saves it), as its card would.
fn follow(state: State, href: &str, post: &ShownPost, full: &dyn Fn(&Media)) {
    let Some(id) = href.strip_prefix(postrinch_render::social::ATTACHMENT) else {
        return crate::links::open(href);
    };
    let Some(media) = post.file(id) else {
        return;
    };
    match media.kind {
        Kind::Picture => full(media),
        _ if media.posted().is_none() => {}
        Kind::File | Kind::Video => state.open_social_file(media),
        Kind::Program => state.save_social_file(media),
    }
}

pub const CSS: &str = r#"
.spost { max-width: 720px; margin: 0 auto; }
.spost-kind { font-size: 12px; color: var(--muted); margin-bottom: 6px; }
.spost-title { margin: 0 0 10px; font-size: 24px; line-height: 1.25; font-weight: 700; color: var(--ink); }
.spost-byline { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; font-size: 13px; color: var(--ink); margin-bottom: 14px; }
.spost-av { width: 24px; height: 24px; border-radius: 50%; color: #fff; font-weight: 700; font-size: 11px; display: flex; align-items: center; justify-content: center; flex: none; }
.spost-said { color: var(--faint); }
.spost-tag { font-size: 11.5px; color: var(--ink-2); background: var(--hover); border-radius: 9px; padding: 1px 8px; }
.spost-cover { margin-bottom: 16px; }
.spost-cover .smedia, .spost-media .smedia, .spost-after .smedia { max-width: 100%; }
.spost-cover .spic { height: 300px; }
.spost-media { margin: 4px 0 14px; }
.spost-media .spic { height: 340px; }
.spost-caption { margin-top: 4px; font-size: 12.5px; color: var(--muted); text-align: center; }
.spost-body { font-size: 15px; line-height: 1.6; color: var(--ink); }
.spost-body p, .spost-body ul, .spost-body ol, .spost-body blockquote, .spost-body pre, .spost-body table { margin: 0 0 12px; }
.spost-body ul, .spost-body ol { padding-left: 24px; }
.spost-body h1 { font-size: 21px; margin: 18px 0 8px; font-weight: 700; line-height: 1.3; }
.spost-body h2 { font-size: 18px; margin: 16px 0 8px; font-weight: 650; line-height: 1.3; }
.spost-body h3, .spost-body h4, .spost-body h5, .spost-body h6 { font-size: 15.5px; margin: 14px 0 6px; font-weight: 600; }
.spost-body blockquote { border-left: 3px solid var(--line); padding-left: 12px; color: var(--ink-2); }
.spost-body code { font-family: "IBM Plex Mono", ui-monospace, monospace; font-size: 13px; background: var(--hover); padding: 1px 4px; border-radius: 4px; }
.spost-body pre { background: var(--hover); border-radius: 6px; padding: 10px 12px; overflow-x: auto; }
.spost-body pre code { background: none; padding: 0; }
.spost-body a { color: var(--accent); }
.spost-body .ofscp-mention { background: var(--mark); border-radius: 3px; padding: 0 2px; }
.spost-after { margin-top: 6px; }
"#;
