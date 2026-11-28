//! U35 (#171): test command runs the command and returns its exit status.

use super::editor_test::*;

#[test]
fn test_command_returns_exit_status_of_configured_command() {
    assert_eq!(test_command_with("true"), Ok(0));
    assert_eq!(test_command_with("false"), Ok(1));
    assert_eq!(test_command_with("true -n extra"), Ok(0));
}

#[test]
fn test_command_reports_missing_program_and_empty_input() {
    assert_eq!(
        test_command_with("octoloco-no-such-program-xyz"),
        Err(TestCommandError::SpawnFailed)
    );
    assert_eq!(test_command_with("   "), Err(TestCommandError::Empty));
}

#[test]
fn control_characters_return_typed_error_without_echoing_input() {
    for input in ["true\n", "tr\u{0}ue", "true\u{1b}[31m", "secret-token\r"] {
        let err = test_command_with(input).unwrap_err();
        assert_eq!(err, TestCommandError::InvalidCharacters);
        assert!(!format!("{err:?}").contains("secret"));
    }
}
