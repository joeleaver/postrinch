//! Words for the bulk store (bulk.rs): subjects, paragraphs and the HTML
//! of newsletters and notifications, made from a seed. The prose is
//! nonsense from a fixed vocabulary; what matters is its volume and shape:
//! newsletters as table layouts with inline styles and pictures, as
//! senders write them, 8 KB and more each.

use std::fmt::Write;

use crate::bulk::Rng;

const WORDS: &[&str] = &[
    "harbor",
    "garden",
    "quiet",
    "repair",
    "lantern",
    "market",
    "season",
    "winter",
    "bridge",
    "copper",
    "maple",
    "studio",
    "ledger",
    "review",
    "draft",
    "update",
    "notes",
    "plan",
    "budget",
    "weekend",
    "invoice",
    "kitchen",
    "window",
    "river",
    "morning",
    "project",
    "schedule",
    "meeting",
    "design",
    "print",
    "paper",
    "order",
    "shipping",
    "return",
    "trail",
    "summit",
    "coffee",
    "bakery",
    "orchard",
    "festival",
    "library",
    "concert",
    "ticket",
    "journey",
    "station",
    "platform",
    "signal",
    "pattern",
    "texture",
    "colour",
    "letter",
    "proposal",
    "contract",
    "timeline",
    "feedback",
    "sketch",
    "palette",
    "workshop",
    "lesson",
    "practice",
    "neighbour",
    "street",
    "corner",
    "porch",
    "fence",
    "ladder",
    "paint",
    "brush",
    "cedar",
    "willow",
    "meadow",
    "stone",
    "glass",
    "linen",
    "wool",
    "thread",
    "button",
    "the",
    "a",
    "and",
    "of",
    "to",
    "in",
    "for",
    "with",
    "on",
    "about",
    "after",
    "before",
    "is",
    "was",
    "will",
    "could",
    "should",
    "we",
    "you",
    "they",
    "our",
    "this",
    "that",
];

/// `n` words, the first capitalised.
pub fn words(rng: &mut Rng, n: usize) -> String {
    let mut out = String::new();
    for i in 0..n {
        let w = WORDS[rng.below(WORDS.len())];
        if i == 0 {
            let mut c = w.chars();
            if let Some(f) = c.next() {
                out.extend(f.to_uppercase());
                out.push_str(c.as_str());
            }
        } else {
            out.push(' ');
            out.push_str(w);
        }
    }
    out
}

/// A subject line.
pub fn subject(rng: &mut Rng) -> String {
    let n = 3 + rng.below(6);
    words(rng, n)
}

/// A paragraph of a few sentences.
pub fn paragraph(rng: &mut Rng) -> String {
    let sentences = 2 + rng.below(4);
    (0..sentences)
        .map(|_| {
            let n = 8 + rng.below(14);
            words(rng, n) + "."
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// A personal message's text: a greeting, paragraphs and a sign-off.
pub fn letter(rng: &mut Rng, to: &str, from: &str) -> String {
    let first = |name: &str| name.split(' ').next().unwrap_or(name).to_owned();
    let paragraphs = 1 + rng.below(4);
    let mut out = format!("Hi {},\n\n", first(to));
    for _ in 0..paragraphs {
        out.push_str(&paragraph(rng));
        out.push_str("\n\n");
    }
    out.push_str(&first(from));
    out
}

/// Where a newsletter's pictures are: shown from the web, or sent inline.
pub enum Picture {
    /// `src` is a URL on the web.
    Web(String),
    /// `src` is `cid:<id>`.
    Inline(String),
}

impl Picture {
    fn src(&self) -> String {
        match self {
            Picture::Web(url) => url.clone(),
            Picture::Inline(cid) => format!("cid:{cid}"),
        }
    }
}

/// A newsletter's HTML and text: a logo, a hero picture, `articles.len()`
/// stories each with its picture, and a footer. `logo` and `hero` and each
/// article's picture are given as where they are.
pub fn newsletter(
    rng: &mut Rng,
    sender: &str,
    logo: &Picture,
    hero: &Picture,
    articles: &[Picture],
) -> (String, String) {
    let accent = format!("#{:06x}", rng.next() & 0x7f7f7f);
    let title = subject(rng);
    let mut text = format!("{sender}: {title}\n\n");
    let mut html = String::with_capacity(40_000);
    let _ = write!(
        html,
        r#"<!doctype html><html><head><meta charset="utf-8"><style>
@media (max-width:620px){{.wrap{{width:100%!important}}.col{{display:block!important;width:100%!important}}}}
a{{color:{accent}}}</style></head>
<body style="margin:0;padding:0;background:#eef0f3;font-family:Helvetica,Arial,sans-serif;color:#2a2d33">
<div style="display:none;max-height:0;overflow:hidden">{preheader}</div>
<table role="presentation" width="100%" cellpadding="0" cellspacing="0" style="background:#eef0f3"><tr><td align="center" style="padding:24px 8px">
<table role="presentation" class="wrap" width="600" cellpadding="0" cellspacing="0" style="background:#ffffff;border-radius:6px;overflow:hidden">
<tr><td style="padding:20px 32px;border-bottom:3px solid {accent}"><img src="{logo}" width="160" height="48" alt="{alt}" style="display:block;border:0"></td></tr>
<tr><td><img src="{hero}" width="600" height="300" alt="" style="display:block;width:100%;height:auto;border:0"></td></tr>
<tr><td style="padding:28px 32px 8px;font:700 28px/1.25 Georgia,serif;color:#1d1f23">{title}</td></tr>
"#,
        preheader = words(rng, 14),
        alt = escaped(sender),
        logo = logo.src(),
        hero = hero.src(),
    );
    for picture in articles {
        let heading = subject(rng);
        let body = paragraph(rng);
        let more = paragraph(rng);
        let _ = writeln!(text, "{heading}\n{body}\n{more}\n");
        let _ = write!(
            html,
            r#"<tr><td style="padding:16px 32px"><table role="presentation" width="100%" cellpadding="0" cellspacing="0"><tr>
<td class="col" width="200" valign="top" style="padding:0 16px 0 0"><img src="{src}" width="184" height="184" alt="" style="display:block;border:0;border-radius:4px"></td>
<td class="col" valign="top" style="font:15px/1.6 Helvetica,Arial,sans-serif;color:#3a3e45">
<p style="margin:0 0 6px;font:700 18px/1.3 Helvetica,Arial,sans-serif;color:#1d1f23">{heading}</p>
<p style="margin:0 0 10px">{body}</p><p style="margin:0 0 12px">{more}</p>
<a href="https://newsletter.example/read/{n}" style="display:inline-block;padding:9px 14px;background:{accent};color:#ffffff;text-decoration:none;border-radius:4px;font:600 13px/1 Helvetica,Arial,sans-serif">Read more</a>
</td></tr></table></td></tr>
"#,
            src = picture.src(),
            n = rng.next() % 100_000,
        );
    }
    let _ = write!(
        html,
        r#"<tr><td style="padding:24px 32px;background:#f6f7f9;font:12px/1.6 Helvetica,Arial,sans-serif;color:#7a7f88">
<p style="margin:0 0 8px">{footer}</p>
<p style="margin:0"><a href="https://newsletter.example/prefs" style="color:#7a7f88">Preferences</a> &middot; <a href="https://newsletter.example/unsubscribe" style="color:#7a7f88">Unsubscribe</a></p>
</td></tr></table></td></tr></table></body></html>"#,
        footer = paragraph(rng),
    );
    text.push_str("Unsubscribe: newsletter.example/unsubscribe\n");
    (html, text)
}

/// `text` as HTML text or an attribute's value: what names and letters
/// carry (`&`, `<`, `>`, quotes) is written as entities.
fn escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

/// A short HTML notification (a receipt, an alert): a logo and a few lines.
pub fn notification(rng: &mut Rng, logo: &Picture) -> (String, String) {
    let lines: Vec<String> = (0..2 + rng.below(3)).map(|_| paragraph(rng)).collect();
    let mut html = format!(
        r#"<div style="font:14px/1.5 Arial,sans-serif;color:#222;max-width:560px;margin:0 auto;padding:16px">
<img src="{}" width="160" height="48" alt="" style="display:block;margin-bottom:12px">"#,
        logo.src()
    );
    for line in &lines {
        let _ = write!(html, r#"<p style="margin:0 0 10px">{line}</p>"#);
    }
    html.push_str("</div>");
    (html, lines.join("\n\n"))
}

/// A personal message showing photos inline, between its lines.
pub fn photo_letter(rng: &mut Rng, text: &str, photos: &[String]) -> String {
    let mut html = String::from(r#"<div dir="ltr">"#);
    for line in text.split("\n\n") {
        let _ = write!(html, "<div>{}</div><div><br></div>", escaped(line));
    }
    for cid in photos {
        let _ = write!(
            html,
            r#"<div><img src="cid:{cid}" alt="photo" width="{}" style="max-width:100%"></div>"#,
            480 + rng.below(160)
        );
    }
    html.push_str("</div>");
    html
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newsletters_are_tens_of_kilobytes_with_their_pictures() {
        let mut rng = Rng::new(1);
        let arts: Vec<_> = (0..6)
            .map(|i| Picture::Web(format!("https://p.example/{i}.jpg")))
            .collect();
        let (html, text) = newsletter(
            &mut rng,
            "Field Notes",
            &Picture::Inline("logo@x".into()),
            &Picture::Web("https://p.example/hero.jpg".into()),
            &arts,
        );
        assert!(html.len() > 8_000, "{}", html.len());
        assert!(html.contains("cid:logo@x"));
        assert_eq!(html.matches("https://p.example/").count(), 7);
        assert!(text.starts_with("Field Notes: "));
    }

    #[test]
    fn names_and_letters_are_escaped_in_the_html() {
        let mut rng = Rng::new(2);
        let (html, _) = newsletter(
            &mut rng,
            "Ben & \"Jo\" <news>",
            &Picture::Inline("logo@x".into()),
            &Picture::Web("https://p.example/hero.jpg".into()),
            &[],
        );
        assert!(html.contains(r#"alt="Ben &amp; &quot;Jo&quot; &lt;news&gt;""#));
        let letter = photo_letter(&mut rng, "Fish & chips <3", &[]);
        assert!(letter.contains("Fish &amp; chips &lt;3"));
    }
}
