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
    let got = with_dirs(
        Some(&std::env::join_paths(["/usr/bin", "/bin"]).unwrap()),
        &extra,
    );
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

// --- Windows launcher lookup (find_program) ---

fn files(present: &[&str]) -> impl Fn(&std::path::Path) -> bool + use<> {
    let set: Vec<PathBuf> = present.iter().map(PathBuf::from).collect();
    move |p| set.contains(&p.to_path_buf())
}

fn path_of(dirs: &[&str]) -> OsString {
    std::env::join_paths(dirs).unwrap()
}

#[test]
fn a_bare_name_finds_a_cmd_launcher_on_path() {
    let path = path_of(&["/a", "/b"]);
    let got = find_program(
        "code",
        Some(&path),
        Some(&os(".COM;.EXE;.BAT;.CMD")),
        &files(&["/b/code.cmd"]),
    );
    assert_eq!(got, Some(PathBuf::from("/b/code.cmd")));
}

#[test]
fn extensions_are_tried_in_pathext_order_and_earlier_dirs_win() {
    let path = path_of(&["/a", "/b"]);
    let both = files(&["/a/code.cmd", "/a/code.exe", "/b/code.exe"]);
    assert_eq!(
        find_program("code", Some(&path), Some(&os(".EXE;.CMD")), &both),
        Some(PathBuf::from("/a/code.exe"))
    );
    assert_eq!(
        find_program("code", Some(&path), Some(&os(".CMD;.EXE")), &both),
        Some(PathBuf::from("/a/code.cmd"))
    );
}

#[test]
fn an_unset_pathext_uses_the_usual_extensions() {
    let path = path_of(&["/a"]);
    assert_eq!(
        find_program("code", Some(&path), None, &files(&["/a/code.bat"])),
        Some(PathBuf::from("/a/code.bat"))
    );
}

#[test]
fn a_name_with_an_extension_is_used_as_is_when_it_exists() {
    let path = path_of(&["/a"]);
    assert_eq!(
        find_program("code.cmd", Some(&path), None, &files(&["/a/code.cmd"])),
        Some(PathBuf::from("/a/code.cmd"))
    );
}

#[test]
fn an_explicit_path_is_not_searched_for_on_path() {
    let path = path_of(&["/a"]);
    let only_on_path = files(&["/a/code.cmd"]);
    assert_eq!(
        find_program("/x/code", Some(&path), None, &only_on_path),
        None
    );
    assert_eq!(
        find_program("/x/code", Some(&path), None, &files(&["/x/code.cmd"])),
        Some(PathBuf::from("/x/code.cmd"))
    );
    assert_eq!(
        find_program(
            r"C:\tools\code",
            None,
            None,
            &files(&[r"C:\tools\code.exe"])
        ),
        Some(PathBuf::from(r"C:\tools\code.exe"))
    );
}

#[test]
fn nothing_found_is_none_and_never_panics_on_odd_input() {
    let path = path_of(&["/a"]);
    assert_eq!(find_program("code", Some(&path), None, &files(&[])), None);
    assert_eq!(
        find_program("code", None, None, &files(&["/a/code.exe"])),
        None
    );
    assert_eq!(find_program("", Some(&path), None, &files(&[])), None);
    assert_eq!(
        find_program("code", Some(&os("")), Some(&os(";;")), &files(&[])),
        None
    );
}

#[test]
fn off_windows_the_program_is_left_alone() {
    if !cfg!(windows) {
        assert_eq!(resolve_program("code"), os("code"));
        assert_eq!(resolve_program("/usr/bin/vim"), os("/usr/bin/vim"));
    }
}

#[test]
fn hiding_the_window_changes_nothing_off_windows() {
    let mut c = std::process::Command::new("true");
    hide_window(&mut c);
    assert!(c.status().unwrap().success());
    assert_eq!(CREATE_NO_WINDOW, 0x0800_0000);
}

// --- development overrides ---

#[test]
fn the_data_dir_is_the_override_when_set_and_not_empty() {
    let d = PathBuf::from("/home/u/.local/share/app");
    assert_eq!(data_dir(d.clone(), None), d);
    assert_eq!(data_dir(d.clone(), Some(os(""))), d);
    assert_eq!(
        data_dir(d, Some(os("/tmp/seed"))),
        PathBuf::from("/tmp/seed")
    );
}

#[test]
fn a_flag_is_on_only_when_set_to_something_other_than_empty_or_zero() {
    assert!(!flag_on(None));
    assert!(!flag_on(Some(os(""))));
    assert!(!flag_on(Some(os("0"))));
    assert!(flag_on(Some(os("1"))));
    assert!(flag_on(Some(os("true"))));
}
