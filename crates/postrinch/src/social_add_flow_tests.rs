use postrinch_store::SocialAccountState;

use super::*;

#[test]
fn a_handle_loses_its_spaces_and_a_leading_at() {
    assert_eq!(handle_typed("  @joe@forumall.app "), "joe@forumall.app");
    assert_eq!(handle_typed("joe@forumall.app"), "joe@forumall.app");
    assert_eq!(shown_actor("joe@forumall.app"), "@joe@forumall.app");
    assert_eq!(domain_of("joe@forumall.app"), "forumall.app");
}

#[test]
fn discovery_failing_leaves_the_person_on_the_handle() {
    let added = look_up_failed(
        "joe@forumall.app",
        &SocialError::AlreadyAdded("joe@forumall.app".into()),
    );
    assert_eq!(
        added,
        Failed::On {
            step: SocialStep::Handle,
            error: "@joe@forumall.app is already added.".into()
        }
    );
    let gone = look_up_failed("joe", &SocialError::Task("x".into()));
    assert!(matches!(
        gone,
        Failed::On {
            step: SocialStep::Handle,
            ..
        }
    ));
}

#[test]
fn a_wrong_password_goes_back_to_the_step_that_asked_for_it() {
    let wrong = SocialError::WrongPassword {
        actor: "joe@forumall.app".into(),
    };
    assert_eq!(
        sign_in_failed(SocialStep::Again, &wrong, false),
        Failed::On {
            step: SocialStep::Again,
            error: "The handle or password is wrong.".into()
        }
    );
    let other = sign_in_failed(SocialStep::Found, &SocialError::Task("lost".into()), false);
    assert!(
        matches!(other, Failed::On { step: SocialStep::Found, error }
            if error.starts_with("Signing in failed. ") && !error.contains("lost"))
    );
}

#[test]
fn what_fails_after_the_password_was_taken_is_not_called_signing_in() {
    let said = |error: &SocialError, signed_in| match sign_in_failed(
        SocialStep::Found,
        error,
        signed_in,
    ) {
        Failed::On { step, error } => {
            assert_eq!(step, SocialStep::Found);
            error
        }
        other => panic!("{other:?}"),
    };
    let missing = SocialError::NotOffered {
        domain: "forumall.app".into(),
        what: "the list of your groups",
    };
    assert_eq!(
        said(&missing, true),
        "forumall.app signed you in, but doesn't offer the list of your groups, so Postrinch can't use it yet."
    );
    let lost = SocialError::Task("lost".into());
    assert_eq!(
        said(&lost, true),
        "Signing in worked, but adding the account failed. Postrinch could not do this on this computer. Try again; if it keeps happening, the log says why."
    );
    assert_eq!(
        said(&lost, false),
        "Signing in failed. Postrinch could not do this on this computer. Try again; if it keeps happening, the log says why."
    );
}

#[test]
fn a_clock_refused_goes_to_the_clock_step() {
    let skewed = SocialError::Unusable {
        actor: "joe@forumall.app".into(),
        state: SocialAccountState::ClockSkewed,
    };
    assert_eq!(
        sign_in_failed(SocialStep::Found, &skewed, true),
        Failed::Skew
    );
}

#[test]
fn the_clock_step_says_by_how_many_minutes() {
    assert!(skew_text("forumall.app", -420).contains("differ by 7 minutes"));
    assert!(skew_text("forumall.app", 61).contains("differ by 1 minute,"));
    assert!(skew_text("forumall.app", 0).contains("more than signatures allow"));
}

#[test]
fn a_sign_up_page_is_the_provider_site() {
    assert_eq!(
        sign_up_page("Social.Example.com/").as_deref(),
        Some("https://social.example.com")
    );
    assert_eq!(
        sign_up_page("https://forumall.app").as_deref(),
        Some("https://forumall.app")
    );
    assert_eq!(sign_up_page("not a site"), None);
    assert_eq!(sign_up_page(""), None);
}
