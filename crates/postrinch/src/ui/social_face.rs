//! A person's face, wherever the window shows someone (the stream, Messages,
//! the reader, lists, calls, their card): their picture, cut round, or the
//! letter on their colour until it comes and where there is none
//! (`social_faces.rs`). The size and place are the caller's class's.

use rinch::prelude::*;

use crate::social_stream_shown::face_color;
use crate::state::State;

/// `user`'s face, of `class`, showing `letter` while it has no picture.
pub fn face(
    __scope: &mut RenderScope,
    state: State,
    user: &str,
    letter: String,
    class: &'static str,
) -> NodeHandle {
    let faces = state.social.faces;
    faces.want(user);
    let style = format!("background: {}", face_color(user));
    let picture = {
        let user = user.to_owned();
        Memo::new(move || faces.src(&user))
    };
    rsx! {
        span { class: class, style: style, aria-hidden: "true",
            if let Some(src) = picture.get() {
                img { class: "sface-pic", src: src, alt: "" }
            } else {
                {letter.clone()}
            }
        }
    }
}

pub const CSS: &str = r#"
.sface-pic { display: block; width: 100%; height: 100%; border-radius: 50%; object-fit: cover; }
"#;

#[cfg(test)]
#[path = "social_face_tests.rs"]
mod tests;
