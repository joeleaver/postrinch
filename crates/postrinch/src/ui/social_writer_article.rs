//! An article being written, after the authoring mockup: the toolbar, a
//! cover, the title, tags, the body in rinch's rich-text editor, kept as
//! Markdown, and the videos and other files after the text, which the
//! editor cannot place (rinch#3091). Pictures go where the caret is, as
//! attachments the body places (§5.3), drawn from their own pixels
//! (social_writer_pictures.rs).

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use rinch::editor::{ImageInput, SelectionAnchor, set_image_source};
use rinch::prelude::*;
use rinch::{Effect, untracked};
use rinch_editor_core::serialize::markdown::{doc_from_markdown, doc_to_markdown};

use crate::social_writer::Writer;
use crate::social_writer_body::tile_ref;
use crate::social_writer_files::Goes;
use crate::social_writer_pictures::tile_source;
use crate::ui::social_tray::{row, tray_tile};

/// Where pictures being read are to go, by what asked for them.
#[derive(Default)]
struct Anchors {
    next: Cell<u64>,
    held: RefCell<HashMap<u64, SelectionAnchor>>,
}

impl Anchors {
    /// Keep `anchor`, under a number to ask with.
    fn keep(&self, anchor: SelectionAnchor) -> u64 {
        let n = self.next.get() + 1;
        self.next.set(n);
        self.held.borrow_mut().insert(n, anchor);
        n
    }

    fn take(&self, n: u64) -> Option<SelectionAnchor> {
        self.held.borrow_mut().remove(&n)
    }
}

#[component]
pub fn writer_article(w: Writer) -> NodeHandle {
    let ed = create_editor();
    ed.set_markdown_shortcuts(true);
    ed.set_placeholder("Write the article");
    // The body names its pictures by their tiles; they show as drawn.
    set_image_source(|attrs| attrs.get_str("src").and_then(tile_source));
    let anchors = Rc::new(Anchors::default());
    let typed = ed.clone();
    ed.on_change(move || w.typed_body(doc_to_markdown(&typed.doc())));
    let held = anchors.clone();
    ed.on_image_input(move |input: ImageInput| {
        let name = input.name.unwrap_or_else(|| pasted_name(&input.mime));
        let asked = held.keep(input.anchor);
        w.take_bytes(name, input.bytes, Goes::Caret(asked));
        // Placed once it is kept.
        None
    });
    let loading = ed.clone();
    Effect::new(move || {
        w.loads.get();
        let body = untracked(|| w.body.get());
        let state = loading.state();
        match doc_from_markdown(state.schema(), &body) {
            Ok(doc) => loading.load_doc(doc),
            Err(error) => tracing::warn!(%error, "an article's body could not be read"),
        }
    });
    let placing = ed.clone();
    let held = anchors.clone();
    Effect::new(move || {
        let due = w.placing.get();
        if due.is_empty() {
            return;
        }
        untracked(|| {
            w.placing.set(Vec::new());
            for (asked, n, _) in due {
                let src = tile_ref(n);
                let placed = match held.take(asked) {
                    Some(anchor) => placing.insert_image_at(&anchor, &src, ""),
                    None => placing.insert_image(&src, ""),
                };
                if !placed {
                    w.not_placed(n);
                }
            }
        });
    });
    let tools = toolbar(__scope, w, ed.clone(), anchors);
    rsx! {
        div { class: "swr-article",
            {tools}
            div { class: "swr-scroll",
                div { class: "swr-ed",
                    {cover(__scope, w)}
                    TextInput {
                        class: "swr-title",
                        placeholder: "Title",
                        value_fn: move || w.title.get(),
                        oninput: move |v: String| w.typed_title(v),
                    }
                    {tags(__scope, w)}
                    div { class: "swr-body", Editor { editor: ed.clone() } }
                    div { class: "swr-after",
                        style: {move || if w.files.with(Vec::is_empty) { "display: none" } else { "" }},
                        div { class: "swr-day", "After the text" }
                        div { class: "stray swr-tray",
                            for item in w.files.get() {
                                div { key: item.n.to_string(), {file_tile(__scope, w, item.clone())} }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// The mockup's toolbar: marks and blocks, a link, a picture at the
/// caret, a video or other file after the text, a line.
fn toolbar(
    __scope: &mut RenderScope,
    w: Writer,
    ed: EditorHandle,
    anchors: Rc<Anchors>,
) -> NodeHandle {
    let mut tool = |shown: &'static str, title: &'static str, command: &'static str| {
        let ed = ed.clone();
        rsx! {
            button { class: "swr-tool", title: title, onclick: move || { ed.command(command); }, {shown} }
        }
    };
    let marks: Vec<NodeHandle> = [
        ("H1", "Heading", "setHeading1"),
        ("H2", "Subheading", "setHeading2"),
        ("B", "Bold", "toggleBold"),
        ("I", "Italic", "toggleItalic"),
        ("\u{27e8}\u{27e9}", "Code", "toggleCode"),
        ("{ }", "Code block", "setCodeBlock"),
        ("\u{275d}", "Quote", "wrapInBlockquote"),
        ("\u{2630}", "List", "toggleBulletList"),
        ("1.", "Numbered list", "toggleOrderedList"),
    ]
    .into_iter()
    .map(|(shown, title, command)| tool(shown, title, command))
    .collect();
    let line = tool("\u{2014} Line", "A line across", "insertHorizontalRule");
    let picture = {
        let ed = ed.clone();
        move || w.pick(Goes::Caret(anchors.keep(ed.anchor_selection())))
    };
    let link = link_tool(__scope, ed);
    rsx! {
        div { class: "swr-tools", data-nofocus: "",
            {marks}
            {link}
            button { class: "swr-tool", title: "A picture where the caret is", onclick: picture, "\u{1f5bc} Picture" }
            button { class: "swr-tool", title: "Shown after the text", onclick: move || w.pick(Goes::After), "\u{1f39e} Video" }
            button { class: "swr-tool", title: "Shown after the text", onclick: move || w.pick(Goes::After), "\u{1f4ce} File" }
            {line}
        }
    }
}

/// 🔗: a link on the words chosen, to the address typed; on a link, it
/// goes.
fn link_tool(__scope: &mut RenderScope, ed: EditorHandle) -> NodeHandle {
    let asking = Signal::new(false);
    let address = Signal::new(String::new());
    let hint = Signal::new(None::<&'static str>);
    let toggle = ed.clone();
    let apply = move || {
        let href = address.get().trim().to_owned();
        if href.is_empty() {
            return;
        }
        if ed.toggle_link(&href) {
            asking.set(false);
            address.set(String::new());
            hint.set(None);
        } else {
            hint.set(Some("Choose the words to link first."));
        }
    };
    rsx! {
        div { class: "swr-link-tool",
            button { class: "swr-tool", title: "Link",
                onclick: move || {
                    if toggle.active_link_href().is_some() {
                        toggle.toggle_link("");
                    } else {
                        asking.update(|a| *a = !*a);
                    }
                },
                "\u{1f517}"
            }
            div { class: "swr-link",
                style: {move || if asking.get() { "" } else { "display: none" }},
                TextInput {
                    class: "swr-link-input",
                    placeholder: "https://\u{2026}",
                    value_fn: move || address.get(),
                    oninput: move |v: String| address.set(v),
                    onsubmit: apply.clone(),
                }
                button { class: "social-btn", onclick: apply, "Link" }
                span { class: "swr-hint", {move || hint.get().unwrap_or_default()} }
            }
        }
    }
}

/// The cover: a picture with Change and Remove, or a place to add one.
fn cover(__scope: &mut RenderScope, w: Writer) -> NodeHandle {
    rsx! {
        div { class: "swr-cover-slot",
            for c in w.cover.get() {
                div { key: format!("{}|{}", c.n, c.thumb.is_some()), class: "swr-cover",
                    {c.thumb.clone().map(|src| rsx! { img { class: "swr-cover-img", src: src.to_string(), alt: "" } })}
                    div { class: "swr-cover-tools",
                        button { class: "social-btn", onclick: move || w.pick(Goes::Cover), "Change cover" }
                        button { class: "social-btn", onclick: move || w.remove_cover(), "Remove" }
                    }
                }
            }
            button { class: "swr-cover-add",
                style: {move || if w.cover.with(Option::is_some) { "display: none" } else { "" }},
                onclick: move || w.pick(Goes::Cover),
                "Add a cover"
            }
        }
    }
}

/// The tags, each with ✕, and "+ tag" to add one.
fn tags(__scope: &mut RenderScope, w: Writer) -> NodeHandle {
    let typed = Signal::new(String::new());
    let add = move || {
        w.add_tag(&typed.get());
        typed.set(String::new());
    };
    rsx! {
        div { class: "swr-tags",
            for tag in w.tags.get() {
                span { key: tag.clone(), class: "swr-tag",
                    {tag.clone()}
                    button { class: "swr-tag-rm", title: "Take the tag off",
                        onclick: {
                            let tag = tag.clone();
                            move || w.remove_tag(&tag)
                        },
                        "\u{2715}"
                    }
                }
            }
            TextInput {
                class: "swr-tag-input",
                placeholder: "+ tag",
                value_fn: move || typed.get(),
                oninput: move |v: String| typed.set(v),
                onsubmit: add,
            }
        }
    }
}

/// A file after the text, or under a memo, with ✕.
pub fn file_tile(
    __scope: &mut RenderScope,
    w: Writer,
    item: crate::social_compose::TrayItem,
) -> NodeHandle {
    let media = item.media.clone();
    let upload = Memo::new(move || w.tile_upload(&media));
    let n = item.n;
    tray_tile(__scope, row(w.files, item), upload, move || {
        w.remove_file(n)
    })
}

/// What a pasted picture is called, by its kind.
fn pasted_name(mime: &str) -> String {
    let ext = match mime {
        "image/jpeg" => "jpg",
        "image/gif" => "gif",
        "image/webp" => "webp",
        _ => "png",
    };
    format!("Pasted picture.{ext}")
}

pub const CSS: &str = r#"
.swr-article { flex: 1; min-height: 0; display: flex; flex-direction: column; }
.swr-tools { display: flex; flex-wrap: wrap; align-items: center; gap: 2px; padding: 6px 14px; border-bottom: 1px solid var(--line-soft); flex: none; }
.swr-tool { border: none; background: none; color: var(--muted); padding: 3px 7px; border-radius: 4px; font: inherit; font-size: 13px; cursor: pointer; }
.swr-tool:hover { background: var(--hover); }
.swr-link-tool { display: flex; align-items: center; gap: 6px; }
.swr-link { display: flex; align-items: center; gap: 6px; }
.swr-link-input { width: 220px; }
.swr-hint { color: var(--muted); font-size: 12px; }
.swr-scroll { flex: 1; min-height: 0; overflow-y: auto; }
.swr-ed { max-width: 700px; margin: 0 auto; padding: 14px 10px 30px; }
.swr-cover-slot { margin-bottom: 14px; }
.swr-cover { height: 170px; border-radius: 10px; position: relative; overflow: hidden; background: var(--hover); }
.swr-cover-img { position: absolute; left: 0; top: 0; width: 100%; height: 100%; object-fit: cover; }
.swr-cover-tools { position: absolute; right: 10px; bottom: 10px; display: flex; gap: 6px; }
.swr-cover-add { width: 100%; height: 44px; border: 1px dashed var(--field); border-radius: 10px; background: none; color: var(--muted); font: inherit; font-size: 13px; cursor: pointer; }
.swr-cover-add:hover { background: var(--hover); }
.swr-title .rinch-text-input__input { border: none; padding: 0; height: 40px; font-size: 26px; font-weight: 700; background: transparent; box-shadow: none; }
.swr-tags { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; margin: 6px 0 16px; }
.swr-tag { display: flex; align-items: center; gap: 4px; padding: 2px 4px 2px 9px; border-radius: 10px; background: var(--accent-tint); color: var(--accent-ink); font-size: 12px; }
.swr-tag-rm { border: none; background: none; color: inherit; padding: 0 3px; font-size: 10px; cursor: pointer; }
.swr-tag-input { width: 110px; }
.swr-tag-input .rinch-text-input__input { border: none; height: 24px; padding: 0 4px; font-size: 12px; background: transparent; box-shadow: none; }
.swr-body { min-height: 220px; font-size: 14.5px; line-height: 1.55; }
.swr-after { margin-top: 18px; }
.swr-day { font-size: 11px; font-weight: 600; letter-spacing: 0.06em; text-transform: uppercase; color: var(--muted); margin-bottom: 8px; }
.swr-tray { border-bottom: 0; }
"#;
