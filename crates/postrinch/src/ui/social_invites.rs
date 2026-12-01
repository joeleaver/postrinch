//! The group panel, after the Joining mockup: opened by ✎ on a group the
//! person manages or moderates, where the view panel opens. Its requests to
//! join, answered by Refuse or Approve, and, for those who manage it, its
//! invites: the form that makes one, the link shown once, and the list to
//! revoke from.

use postrinch_commands::SocialDirectoryGroup;
use postrinch_social::{GroupInvite, PendingRequest};
use rinch::prelude::*;

use crate::social_directory::{GroupAt, group_name, may_answer, may_manage};
use crate::social_invites::{EXPIRES, InviteForm, USES};
use crate::social_invites_shown::{ago, channel_choices, invite_about, invite_title, role_choices};
use crate::social_shown::uri_provider;
use crate::social_stream_shown::{author_names, face_color, initial};
use crate::state::State;

/// The panel, while it is open.
#[component]
pub fn group_panel(state: State) -> NodeHandle {
    let ui = state.social.join.invites;
    // The group as listed, and nothing more while its row is loaded again.
    let group = Memo::new(move || ui.open.get().and_then(|at| state.social.join.group(&at)));
    // Keyed on what the panel is built from, so a form being filled is not
    // lost to a reload that changes nothing in it.
    rsx! {
        section { class: "social-panel", aria-label: "Group",
            for group in group.get() {
                div {
                    key: format!(
                        "{}|{}|{}|{:?}|{:?}|{:?}",
                        group.account, group.uri, group.name, group.standing,
                        channel_choices(group), role_choices(group)
                    ),
                    class: "social-panel-inner",
                    {body(__scope, state, group.clone())}
                }
            }
        }
    }
}

#[component]
fn body(state: State, group: SocialDirectoryGroup) -> NodeHandle {
    let ui = state.social.join.invites;
    let requests = may_answer(&group).then(|| requests_part(__scope, state));
    let invites = may_manage(&group).then(|| invites_part(__scope, state, &group));
    let (name, provider) = (
        group_name(&group),
        uri_provider(&group.uri).unwrap_or_default(),
    );
    rsx! {
        div { class: "social-panel-parts",
            div { class: "social-panel-body",
                h3 { class: "social-panel-title",
                    {name}
                    span { class: "social-sub", {provider} }
                }
                {requests}
                {invites}
            }
            // A keyed loop, not `if let` (rinch#2105).
            for why in ui.trouble.get() {
                p { key: why.clone(), class: "social-trouble", role: "alert", {why.clone()} }
            }
            div { class: "social-actions",
                span { class: "social-spacer" }
                button { class: "social-btn", onclick: move || ui.close(), "Close" }
            }
        }
    }
}

/// What a list not read yet, or with nothing in it, says in its place.
fn in_place_of<T>(list: &Option<Vec<T>>, failed: bool, none: &'static str) -> &'static str {
    match list {
        Some(list) if list.is_empty() => none,
        Some(_) => "",
        // Why is said at the foot.
        None if failed => "",
        None => "Loading\u{2026}",
    }
}

/// Requests to join.
fn requests_part(__scope: &mut RenderScope, state: State) -> NodeHandle {
    let ui = state.social.join.invites;
    let requests = Memo::new(move || ui.requests.get().unwrap_or_default());
    let instead = Memo::new(move || {
        let failed = ui.trouble.with(Option::is_some);
        ui.requests
            .with(|r| in_place_of(r, failed, "Nobody is asking to join."))
    });
    rsx! {
        div { class: "sinv-part",
            div { class: "sinv-sect", "Requests to join" }
            p {
                class: "social-hint flush",
                style: {move || if instead.get().is_empty() { "display: none" } else { "" }},
                {move || instead.get()}
            }
            for request in requests.get() {
                div { key: request.id.clone(), {request_row(__scope, state, request.clone())} }
            }
        }
    }
}

/// Someone asking to join: who, when, what they say, Refuse and Approve.
#[component]
fn request_row(state: State, request: PendingRequest) -> NodeHandle {
    let busy = state.social.join.invites.busy;
    let (name, address) = author_names(&request.user);
    let face = format!("background: {}", face_color(&request.user));
    let letter = initial(&request.user);
    let when = format!(
        "{address} \u{b7} {}",
        ago(request.requested_at, &crate::dates::now())
    );
    let said = request.message.clone().filter(|m| !m.is_empty()).map(|m| {
        let quoted = format!("\u{201c}{m}\u{201d}");
        rsx! { div { class: "sinv-said", {quoted} } }
    });
    let (refuses, approves) = (request.id.clone(), request.id.clone());
    rsx! {
        div { class: "sinv-request",
            span { class: "smsg-av", style: face, aria-hidden: "true", {letter} }
            div { class: "sinv-who",
                div { b { {name} } " " span { class: "sinv-when", {when} } }
                {said}
            }
            div { class: "sinv-acts",
                button {
                    class: "social-btn",
                    disabled: {move || busy.get()},
                    onclick: move || state.answer_join_request(&refuses, false),
                    "Refuse"
                }
                button {
                    class: "social-btn filled",
                    disabled: {move || busy.get()},
                    onclick: move || state.answer_join_request(&approves, true),
                    "Approve"
                }
            }
        }
    }
}

/// Invites: the new one's link, the form, and those there are.
fn invites_part(
    __scope: &mut RenderScope,
    state: State,
    group: &SocialDirectoryGroup,
) -> NodeHandle {
    let ui = state.social.join.invites;
    let invites = Memo::new(move || ui.invites.get().unwrap_or_default());
    let instead = Memo::new(move || {
        let failed = ui.trouble.with(Option::is_some);
        ui.invites
            .with(|i| in_place_of(i, failed, "No invites yet."))
    });
    let at = GroupAt::of(group);
    let owned = |list: Vec<(&str, &str)>| -> Vec<(String, String)> {
        list.into_iter()
            .map(|(v, l)| (v.to_owned(), l.to_owned()))
            .collect()
    };
    let lands = field(__scope, state, "Lands in", channel_choices(group), |f| {
        &mut f.channel
    });
    let role = field(__scope, state, "Role", role_choices(group), |f| &mut f.role);
    let uses = field(__scope, state, "Uses", owned(USES.to_vec()), |f| {
        &mut f.uses
    });
    let expires = field(__scope, state, "Expires", owned(EXPIRES.to_vec()), |f| {
        &mut f.days
    });
    rsx! {
        div { class: "sinv-part",
            div { class: "sinv-sect", "Invites" }
            for (_, link) in ui.link.get() {
                div { key: link.clone(), class: "sinv-made",
                    div { class: "sinv-link",
                        span { class: "sinv-url", {link.clone()} }
                        button { class: "social-btn filled", onclick: move || ui.copy_link(),
                            {move || if ui.copied.get() { "Copied \u{2713}" } else { "Copy" }}
                        }
                    }
                    p { class: "social-hint", "Shown once: copy it now. The invite stays below, to revoke." }
                }
            }
            div { class: "sinv-form", {lands} {role} }
            div { class: "sinv-form", {uses} {expires} }
            div { class: "sinv-make",
                button {
                    class: "social-btn filled",
                    disabled: {move || ui.busy.get()},
                    onclick: move || state.make_group_invite(),
                    "Make an invite"
                }
            }
            p {
                class: "social-hint flush",
                style: {move || if instead.get().is_empty() { "display: none" } else { "" }},
                {move || instead.get()}
            }
            for invite in invites.get() {
                div { key: format!("{}|{}", invite.id, invite.uses),
                    {invite_row(__scope, state, invite.clone(), at.clone())}
                }
            }
        }
    }
}

/// One of the form's choices.
fn field(
    __scope: &mut RenderScope,
    state: State,
    label: &'static str,
    choices: Vec<(String, String)>,
    of: fn(&mut InviteForm) -> &mut String,
) -> NodeHandle {
    let form = state.social.join.invites.form;
    let data: Vec<SelectOption> = choices
        .into_iter()
        .map(|(value, label)| SelectOption::new(value, label))
        .collect();
    rsx! {
        div { class: "social-field",
            span { class: "social-label", {label} }
            Select {
                data: data,
                value_fn: move || of(&mut form.get()).clone(),
                onchange: move |v: String| form.update(|f| *of(f) = v),
            }
        }
    }
}

/// An invite, with Revoke.
#[component]
fn invite_row(state: State, invite: GroupInvite, at: GroupAt) -> NodeHandle {
    let ui = state.social.join.invites;
    let listed = state.social.join.group(&at);
    let title = invite_title(&invite, listed.as_ref());
    let about = invite_about(&invite, &at.account, &crate::dates::now());
    let id = invite.id.clone();
    rsx! {
        div { class: "sinv-invite",
            div { class: "sinv-who",
                div { {title} }
                div { class: "sinv-about", {about} }
            }
            button {
                class: "social-btn",
                disabled: {move || ui.busy.get()},
                onclick: move || state.revoke_group_invite(&id),
                "Revoke"
            }
        }
    }
}

pub const CSS: &str = r#"
.sinv-part { display: flex; flex-direction: column; flex-shrink: 0; }
.sinv-sect { margin: 18px 0 8px; color: var(--muted); font-size: 12px; font-weight: 600; }
.sinv-request, .sinv-invite { display: flex; align-items: center; gap: 10px; padding: 8px 0; border-bottom: 1px solid var(--line-soft); font-size: 13px; }
.sinv-who { flex: 1; min-width: 0; overflow-wrap: anywhere; }
.sinv-when { color: var(--faint); }
.sinv-said { color: var(--ink-2); font-size: 12.5px; }
.sinv-about { color: var(--muted); font-size: 12px; }
.sinv-acts { display: flex; gap: 6px; flex-shrink: 0; }
.sinv-request .smsg-av { flex-shrink: 0; }
.sinv-form { display: flex; gap: 10px; }
.sinv-form .social-field { flex: 1; min-width: 0; }
.sinv-make { display: flex; justify-content: flex-end; margin-bottom: 8px; }
.sinv-made { margin-bottom: 12px; }
.sinv-link {
    display: flex; align-items: center; gap: 6px; padding: 6px 6px 6px 10px;
    border: 1px solid var(--accent); border-radius: 8px; background: var(--accent-tint);
    color: var(--accent-ink); font-family: "IBM Plex Mono", ui-monospace, monospace; font-size: 12px;
}
.sinv-url { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_says_it_loads_or_is_empty_but_not_that_it_failed_twice() {
        assert_eq!(in_place_of::<u8>(&None, false, "None."), "Loading\u{2026}");
        assert_eq!(in_place_of::<u8>(&None, true, "None."), "");
        assert_eq!(in_place_of::<u8>(&Some(vec![]), false, "None."), "None.");
        assert_eq!(in_place_of(&Some(vec![1]), false, "None."), "");
    }
}
