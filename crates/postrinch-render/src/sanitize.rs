//! Mail through rinch's cleaner (`rinch_html::clean`: the allow-list,
//! style sheets applied inline, inline styles filtered, links limited to
//! http, https and mailto), with mail's own rule for pictures: the ones the
//! message carries (`cid:`) inline, `data:` pictures kept, and pictures on the
//! web only when the person asked for them, counting the ones held back.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use rinch_html::{Policy, clean, clean_at};

use crate::{Inline, Options, Rendered};

/// Sanitize an HTML document (or fragment) into the inside of its body.
/// `inline` maps Content-IDs to `data:` URLs for the pictures the message
/// carries.
pub fn sanitize(html: &str, inline: &[(String, String)], options: Options) -> Rendered {
    sanitize_shared(html, &Inline::from(inline), options)
}

/// [`sanitize`], with the message's pictures shared rather than copied: the
/// picture rule holds them for as long as the cleaner runs.
pub(crate) fn sanitize_shared(html: &str, inline: &Inline, options: Options) -> Rendered {
    let hidden = Arc::new(AtomicUsize::new(0));
    let inline = inline.clone();
    let counted = hidden.clone();
    let policy = Policy {
        picture: Arc::new(move |src| {
            let src = src.trim();
            let lower = src.to_ascii_lowercase();
            if lower.starts_with("cid:") {
                // Of two parts with one id, the last, as a map of them by
                // id kept.
                let id = &src[4..];
                return inline
                    .iter()
                    .rfind(|(i, _)| i == id)
                    .map(|(_, url)| url.clone());
            }
            if lower.starts_with("data:image/") {
                return Some(src.to_owned());
            }
            if lower.starts_with("http://") || lower.starts_with("https://") {
                if options.remote {
                    return Some(src.to_owned());
                }
                counted.fetch_add(1, Ordering::Relaxed);
            }
            None
        }),
        ..Policy::default()
    };
    let cleaned = match options.width {
        Some(width) => clean_at(html, &policy, width),
        None => clean(html, &policy),
    };
    Rendered {
        html: cleaned.html,
        body_style: cleaned.body_style,
        from_html: true,
        remote_hidden: hidden.load(Ordering::Relaxed),
        document: String::new(),
        remote: options.remote,
        plain: false,
    }
}

/// Mail's picture rule for a view that cleans a message itself (rinch's
/// `HtmlView` given [`Rendered::document`](crate::Rendered::document), whose
/// pictures are already inlined): `data:` pictures, and pictures from the
/// web when `remote`.
pub fn policy(remote: bool) -> Policy {
    Policy {
        picture: Arc::new(move |src| {
            let src = src.trim();
            let lower = src.to_ascii_lowercase();
            let web = lower.starts_with("http://") || lower.starts_with("https://");
            (lower.starts_with("data:image/") || (remote && web)).then(|| src.to_owned())
        }),
        ..Policy::default()
    }
}
