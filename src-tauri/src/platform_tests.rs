use super::*;

fn os(s: &str) -> OsString {
    OsString::from(s)
}

#[test]
fn home_prefers_home_then_userprofile_and_skips_empty() {
    assert_eq!(
        home_from(Some(os("/h")), Some(os("C:\\u"))),
        Some(PathBuf::from("/h"))
    );
    assert_eq!(
        home_from(None, Some(os("C:\\u"))),
        Some(PathBuf::from("C:\\u"))
    );
    assert_eq!(
        home_from(Some(os("")), Some(os("C:\\u"))),
        Some(PathBuf::from("C:\\u"))
    );
    assert_eq!(home_from(None, None), None);
}

#[test]
fn with_dirs_appends_missing_dirs_after_the_existing_ones() {
    let extra = [
        PathBuf::from("/opt/homebrew/bin"),
        PathBuf::from("/usr/bin"),
    ];
    let got = with_dirs(Some(&os("/usr/bin:/bin")), &extra);
    let dirs: Vec<PathBuf> = std::env::split_paths(&got).collect();
    assert_eq!(
        dirs,
        [
            PathBuf::from("/usr/bin"),
            PathBuf::from("/bin"),
            PathBuf::from("/opt/homebrew/bin")
        ]
    );
}

#[test]
fn with_dirs_copes_with_an_unset_path() {
    let got = with_dirs(None, &[PathBuf::from("/opt/homebrew/bin")]);
    assert_eq!(got, os("/opt/homebrew/bin"));
}

#[test]
fn tool_path_is_only_set_on_macos() {
    assert_eq!(tool_path().is_some(), cfg!(target_os = "macos"));
}

#[test]
fn plain_path_drops_the_verbatim_prefix_only_when_it_is_safe() {
    assert_eq!(
        plain_path(PathBuf::from(r"\\?\C:\Users\me\code")),
        PathBuf::from(r"C:\Users\me\code")
    );
    assert_eq!(
        plain_path(PathBuf::from(r"\\?\UNC\host\share\x")),
        PathBuf::from(r"\\host\share\x")
    );
    // A verbatim path with no plain form, and ordinary paths, are untouched.
    assert_eq!(
        plain_path(PathBuf::from(r"\\?\Volume{1}\x")),
        PathBuf::from(r"\\?\Volume{1}\x")
    );
    assert_eq!(
        plain_path(PathBuf::from("/home/me/code")),
        PathBuf::from("/home/me/code")
    );
}

#[test]
fn split_command_groups_quoted_words_and_keeps_backslashes() {
    assert_eq!(split_command("code --wait"), ["code", "--wait"]);
    assert_eq!(split_command("  code   -n  "), ["code", "-n"]);
    assert_eq!(
        split_command(r#""C:\Program Files\Code\code.exe" --wait"#),
        [r"C:\Program Files\Code\code.exe", "--wait"]
    );
    assert_eq!(
        split_command("open -a 'Visual Studio Code'"),
        ["open", "-a", "Visual Studio Code"]
    );
    assert_eq!(split_command(r#"a "" b"#), ["a", "", "b"]);
    assert_eq!(split_command(r#"x "unclosed arg"#), ["x", "unclosed arg"]);
    assert!(split_command("   ").is_empty());
}

#[test]
fn tilde_rest_accepts_both_separators() {
    assert_eq!(tilde_rest("~/code"), Some("code"));
    assert_eq!(tilde_rest("~\\code"), Some("code"));
    assert_eq!(tilde_rest("~"), None);
    assert_eq!(tilde_rest("/abs"), None);
}
