//! Profile, over a private conversation (the Social mockup's "Messages:
//! Profile"): who it is with, as far as they tell, and the groups shared.
//! Nothing is changed here.

use postrinch_model::name_for_window;
use rinch::prelude::*;

use crate::social_add_flow::shown_actor;
use crate::social_messages::{presence_class, presence_word};
use crate::social_stream_shown::initial;
use crate::state::State;
use crate::ui::social_face::face;
use crate::ui::social_messages::presence;

#[component]
pub fn social_person(state: State) -> NodeHandle {
    let with = Memo::new(move || state.open_conversation().map(|p| (p.place.account, p.name)));
    rsx! {
        div { class: "sperson", role: "dialog", aria-label: "Profile",
            for (account, user) in with.get() {
                div { key: format!("{account}|{user}"), {about(__scope, state, account.clone(), user.clone())} }
            }
        }
    }
}

/// The line about the groups shared; nothing where none is known.
fn both_in(groups: &[String]) -> String {
    let names: Vec<String> = groups.iter().map(|g| name_for_window(g)).collect();
    match names.as_slice() {
        [] => String::new(),
        [only] => format!("Both in {only}"),
        [first @ .., last] => format!("Both in {} and {last}", first.join(", ")),
    }
}

#[component]
fn about(state: State, account: String, user: String) -> NodeHandle {
    let face = face(
        __scope,
        state,
        &user,
        initial(&user),
        "smsg-av sperson-face",
    );
    let address = shown_actor(&user);
    let copies = address.clone();
    let address = name_for_window(&address);
    let copied = Signal::new(false);
    let at = (account, user);
    let name = Memo::new({
        let (account, user) = at.clone();
        move || state.person_name(&account, &user)
    });
    let now = Memo::new({
        let (account, user) = at.clone();
        move || presence(state, &account, &user)
    });
    let bio = Memo::new({
        let (account, user) = at.clone();
        move || state.person_bio(&account, &user).unwrap_or_default()
    });
    let shared = Memo::new({
        let (account, user) = at;
        move || both_in(&state.groups_shared(&account, &user))
    });
    let shown = |text: String| if text.is_empty() { "display: none" } else { "" };
    rsx! {
        div {
            div { class: "sperson-top",
                button { class: "sperson-close", title: "Close the profile", onclick: move || state.social.messages.profile.set(false), "\u{2715}" }
            }
            {face}
            h3 { {move || name.get()} }
            p { {address} }
            p { class: "sperson-presence", style: {move || shown(presence_word(now.get()).to_owned())},
                span { class: {move || format!("{} sperson-dot", presence_class(now.get()))} }
                span { {move || presence_word(now.get())} }
            }
            p { class: "sperson-bio", style: {move || shown(bio.get())}, {move || bio.get()} }
            p { style: {move || shown(shared.get())}, {move || shared.get()} }
            button {
                class: "social-ghost sperson-copy",
                onclick: move || copied.set(rinch::clipboard::copy_text(&copies).is_ok()),
                {move || if copied.get() { "Copied" } else { "Copy address" }}
            }
        }
    }
}

pub const CSS: &str = r#"
.sperson { position: absolute; right: 0; top: 0; bottom: 0; width: 300px; overflow-y: auto; background: var(--surface); border-left: 1px solid var(--line); box-shadow: -8px 0 24px rgba(0,0,0,.08); padding: 14px 18px; }
.sperson-top { display: flex; justify-content: flex-end; }
.sperson-close { border: none; background: none; color: var(--muted); font-size: 14px; cursor: pointer; }
.smsg-av.sperson-face { width: 76px; height: 76px; margin-top: 6px; font-size: 28px; }
.sperson h3 { margin: 10px 0 0; font-size: 16px; }
.sperson p { margin: 4px 0; color: var(--muted); font-size: 13px; overflow-wrap: anywhere; }
.sperson p.sperson-bio { color: var(--ink); margin: 12px 0; white-space: pre-wrap; }
.sperson-presence { display: flex; align-items: center; gap: 6px; }
.sdm-dot.sperson-dot { position: static; border: none; }
.sperson .sperson-copy { display: inline-flex; margin-top: 10px; }
"#;

#[cfg(test)]
mod tests {
    use super::both_in;

    #[test]
    fn the_groups_shared_are_listed() {
        let groups = |names: &[&str]| names.iter().map(|n| n.to_string()).collect::<Vec<_>>();
        assert_eq!(both_in(&[]), "");
        let i = |name: &str| format!("\u{2068}{name}\u{2069}");
        assert_eq!(both_in(&groups(&["A"])), format!("Both in {}", i("A")));
        assert_eq!(
            both_in(&groups(&["A", "B", "C"])),
            format!("Both in {}, {} and {}", i("A"), i("B"), i("C"))
        );
    }
}
