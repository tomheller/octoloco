use super::mention::*;

#[test]
fn finds_user_and_team_handles_without_case() {
    assert_eq!(
        handles("Hey @Tom-Work and @Acme/Core-Team, ping @tom-work again."),
        ["tom-work", "acme/core-team"]
    );
    assert_eq!(handles("(@tom) @tom."), ["tom"]);
}

#[test]
fn a_longer_login_is_not_a_shorter_one() {
    assert_eq!(handles("@tomato and @tom-work"), ["tomato", "tom-work"]);
    assert!(!names_me("tomato", "tom", &[]));
    assert!(names_me("x tom", "TOM", &[]));
}

#[test]
fn teams_match_only_my_teams() {
    let mine = vec!["acme/core".to_string()];
    assert!(names_me("acme/core", "tom", &mine));
    assert!(names_me("ACME/Core", "tom", &mine));
    assert!(!names_me("acme/other", "tom", &mine));
    assert!(!names_me("acme", "tom", &mine));
}

#[test]
fn text_github_does_not_notify_for_is_ignored() {
    assert!(handles("mail me at tom@example.com").is_empty());
    assert!(handles("> @tom said this earlier").is_empty());
    assert!(handles("run `@tom` literally").is_empty());
    assert!(handles("```\n@tom\n```\nnothing").is_empty());
    assert!(handles("a lone @ and @- and @@x").is_empty());
}

#[test]
fn storage_form_is_none_when_nobody_is_mentioned() {
    assert_eq!(joined("no mentions"), None);
    assert_eq!(joined("@a @B/c").as_deref(), Some("a b/c"));
}
