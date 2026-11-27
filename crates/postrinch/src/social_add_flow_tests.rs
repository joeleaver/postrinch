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
        sign_in_failed(SocialStep::Again, &wrong),
        Failed::On {
            step: SocialStep::Again,
            error: "The handle or password is wrong.".into()
        }
    );
    let other = sign_in_failed(SocialStep::Found, &SocialError::Task("lost".into()));
    assert!(
        matches!(other, Failed::On { step: SocialStep::Found, error } if error.contains("lost"))
    );
}

#[test]
fn a_clock_refused_goes_to_the_clock_step() {
    let skewed = SocialError::Unusable {
        actor: "joe@forumall.app".into(),
        state: SocialAccountState::ClockSkewed,
    };
    assert_eq!(sign_in_failed(SocialStep::Found, &skewed), Failed::Skew);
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
