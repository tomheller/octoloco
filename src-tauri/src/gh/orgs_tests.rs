//! S5 viewer orgs: the pinned `user/orgs` allow-list shapes, page parsing
//! and bounded pagination.

use super::{allowlist, client::FixtureGhClient, error::GhError, orgs::*, runner};
use serde_json::{Value, json};
use std::sync::Mutex;

fn v(s: &str) -> Vec<String> {
    s.split_whitespace().map(String::from).collect()
}

fn allowed(s: &str) -> bool {
    allowlist::check(&v(s)).is_ok()
}

fn fixture(name: &str) -> Value {
    let s = std::fs::read_to_string(format!("tests/fixtures/{name}")).unwrap();
    serde_json::from_str(&s).unwrap()
}

// --- S5 clause 1 (#37): the allow-list accepts exactly the paged user/orgs shapes ---

#[test]
fn pinned_org_page_shapes_are_accepted() {
    assert!(allowed("api user/orgs?per_page=100"));
    for p in 1..=MAX_ORG_PAGES {
        assert!(
            allowed(&format!("api user/orgs?per_page=100&page={p}")),
            "{p}"
        );
        // The runner's pin (`--hostname github.com` after `api`) also passes.
        assert!(allowed(&format!(
            "api --hostname github.com user/orgs?per_page=100&page={p}"
        )));
    }
}

#[test]
fn every_built_org_page_is_allow_listed_and_pinned_to_github_com() {
    for p in 1..=MAX_ORG_PAGES {
        let args = orgs_page_args(p).unwrap();
        assert_eq!(
            args,
            [
                "api".to_string(),
                format!("user/orgs?per_page=100&page={p}")
            ]
        );
        allowlist::check(&args).expect("built page must be allow-listed");
        let cmd = runner::build(&args).expect("builds");
        let built: Vec<String> = cmd
            .as_std()
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            built,
            [
                "api",
                "--hostname",
                "github.com",
                &format!("user/orgs?per_page=100&page={p}")
            ]
        );
    }
    for p in [0, MAX_ORG_PAGES + 1, u32::MAX] {
        assert!(
            matches!(orgs_page_args(p), Err(GhError::Forbidden(_))),
            "{p}"
        );
    }
}

#[test]
fn other_org_paths_and_query_variants_are_refused() {
    let bad = [
        // Other paths in the family, other spellings of the same path.
        "api user/orgs",
        "api /user/orgs?per_page=100",
        "api User/Orgs?per_page=100",
        "api USER/ORGS?per_page=100",
        "api user//orgs?per_page=100",
        "api user/./orgs?per_page=100",
        "api user/x/../orgs?per_page=100",
        "api user/orgs/?per_page=100",
        "api user\\orgs?per_page=100",
        "api user/orgs/example-org",
        "api user/memberships/orgs",
        "api user/memberships/orgs?per_page=100",
        "api users/octocat/orgs",
        "api users/octocat/orgs?per_page=100",
        "api https://api.github.com/user/orgs?per_page=100",
        "api https://api.github.com/user/orgs?per_page=100&page=2",
        "api HTTPS://API.GITHUB.COM/user/orgs?per_page=100",
        // Query tricks.
        "api user/orgs?per_page=50",
        "api user/orgs?per_page=1000",
        "api user/orgs?per_page=100&page=",
        "api user/orgs?per_page=100&page=0",
        "api user/orgs?per_page=100&page=02",
        "api user/orgs?per_page=100&page=11",
        "api user/orgs?per_page=100&page=99999999999",
        "api user/orgs?per_page=100&page=-1",
        "api user/orgs?per_page=100&page=+2",
        "api user/orgs?per_page=100&page=2a",
        "api user/orgs?per_page=100&page=١",
        "api user/orgs?per_page=100&page=2&page=3",
        "api user/orgs?per_page=100&page=2&x=1",
        "api user/orgs?per_page=100&page=2&method=POST",
        "api user/orgs?per_page=100&page=2#x",
        "api user/orgs?per_page=100#x",
        "api user/orgs?page=2&per_page=100",
        "api user/orgs?per_page=100&&page=2",
        "api user/orgs?per_page=100;page=2",
        "api user/orgs?per_page=100&page=2&",
        "api user/orgs?per_page=100&page=2?",
        "api user/orgs?per_page=100%26page=2",
        "api user/orgs?_method=POST",
    ];
    for s in bad {
        assert!(!allowed(s), "{s} must be refused");
    }
}

#[test]
fn any_extra_flag_or_non_get_method_is_refused() {
    let ep = "user/orgs?per_page=100&page=2";
    let flags = [
        "-X GET",
        "-X POST",
        "-X PATCH",
        "-X DELETE",
        "--method GET",
        "--method=PUT",
        "--paginate",
        "--slurp",
        "-i",
        "--include",
        "--silent",
        "--verbose",
        "-q .[].login",
        "--jq .",
        "-t x",
        "-H Accept:application/json",
        "-H X-HTTP-Method-Override:DELETE",
        "--cache 1h",
        "-p x",
        "-f a=b",
        "-F a=b",
        "--hostname example.com",
        "--hostname api.github.com",
        "--hostname=github.com",
        "--hostname GITHUB.COM.evil",
    ];
    for f in flags {
        for s in [format!("api {f} {ep}"), format!("api {ep} {f}")] {
            assert!(!allowed(&s), "{s} must be refused");
        }
    }
    // Extra endpoints and a dangling flag.
    assert!(!allowed(&format!("api {ep} {ep}")));
    assert!(!allowed(&format!("api {ep} user")));
    assert!(!allowed(&format!("api {ep} --hostname")));
    assert!(!allowed(&format!(
        "api --hostname github.com {ep} --hostname github.com"
    )));
}

#[test]
fn page_number_rule_is_digits_without_leading_zero_in_range() {
    for n in ["1", "2", "9", "10"] {
        assert!(page_number_ok(n), "{n}");
    }
    for n in [
        "",
        "0",
        "01",
        "11",
        "100",
        "-1",
        "+1",
        " 1",
        "1 ",
        "1e1",
        "٣",
        "4294967296",
    ] {
        assert!(!page_number_ok(n), "{n:?}");
    }
}

// --- S5 clause 2 (#37): recorded pages parse into typed logins; bad entries are Parse ---

#[test]
fn recorded_org_page_parses_into_typed_logins() {
    let orgs = parse_orgs_page(&fixture("user_orgs.json")).unwrap();
    let logins: Vec<&str> = orgs.iter().map(|o| o.login.as_str()).collect();
    assert_eq!(logins, ["example-org", "example-labs", "Widget-Co-2"]);
    assert_eq!(
        parse_orgs_page(&json!([])).unwrap(),
        Vec::<ViewerOrg>::new()
    );
}

#[tokio::test]
async fn fixture_client_serves_recorded_org_pages() {
    let files = [(
        "user_orgs".to_string(),
        std::fs::read_to_string("tests/fixtures/user_orgs.json").unwrap(),
    )]
    .into_iter()
    .collect();
    let c = FixtureGhClient { files };
    let orgs = fetch_viewer_orgs(&c).await.unwrap();
    assert_eq!(
        orgs,
        [
            ViewerOrg {
                login: "example-org".into()
            },
            ViewerOrg {
                login: "example-labs".into()
            },
            ViewerOrg {
                login: "Widget-Co-2".into()
            },
        ]
    );
}

#[test]
fn null_and_wrong_shape_entries_are_typed_parse_errors() {
    let page = |entry: Value| {
        let mut v = fixture("user_orgs.json");
        v[1] = entry;
        v
    };
    let cases: Vec<(&str, Value)> = vec![
        ("null page", Value::Null),
        ("object page", json!({"login": "example-org"})),
        ("string page", json!("example-org")),
        ("number page", json!(1)),
        ("message object", json!({"message": "Not Found"})),
        ("null entry", page(Value::Null)),
        ("string entry", page(json!("example-org"))),
        ("array entry", page(json!(["example-org"]))),
        ("number entry", page(json!(7))),
        ("no login", page(json!({"id": 1}))),
        ("null login", page(json!({"login": null}))),
        ("number login", page(json!({"login": 42}))),
        ("object login", page(json!({"login": {"x": 1}}))),
        ("empty login", page(json!({"login": ""}))),
        ("space in login", page(json!({"login": "example org"}))),
        ("qualifier in login", page(json!({"login": "a repo:x/y"}))),
        ("leading hyphen", page(json!({"login": "-x"}))),
        ("trailing hyphen", page(json!({"login": "x-"}))),
        ("double hyphen", page(json!({"login": "a--b"}))),
        ("colon", page(json!({"login": "org:evil"}))),
        ("newline", page(json!({"login": "a\nb"}))),
        ("unicode", page(json!({"login": "ünicode"}))),
        ("too long", page(json!({"login": "a".repeat(40)}))),
    ];
    for (name, v) in cases {
        match std::panic::catch_unwind(|| parse_orgs_page(&v)) {
            Ok(Err(GhError::Parse(_))) => {}
            other => panic!("{name}: expected Parse error, got {other:?}"),
        }
    }
}

// --- S5 clause 3 (#37): pagination follows to the last page with a bounded page count ---

/// Serves numbered pages and records which pages were asked for.
struct Pages {
    pages: Vec<Result<Value, GhError>>,
    asked: Mutex<Vec<u32>>,
}

impl Pages {
    fn new(pages: Vec<Result<Value, GhError>>) -> Self {
        Pages {
            pages,
            asked: Mutex::new(Vec::new()),
        }
    }
    fn asked(&self) -> Vec<u32> {
        self.asked.lock().unwrap().clone()
    }
}

impl OrgsClient for Pages {
    async fn viewer_orgs_page(&self, page: u32) -> Result<Value, GhError> {
        self.asked.lock().unwrap().push(page);
        self.pages
            .get(page as usize - 1)
            .cloned()
            .unwrap_or_else(|| Err(GhError::Parse(format!("unscripted page {page}"))))
    }
}

/// `n` orgs named `<prefix>-<i>`.
fn org_page(prefix: &str, n: usize) -> Value {
    Value::Array(
        (0..n)
            .map(|i| json!({"login": format!("{prefix}-{i}"), "id": i}))
            .collect(),
    )
}

#[tokio::test]
async fn follows_full_pages_to_the_short_last_page() {
    let c = Pages::new(vec![
        Ok(org_page("a", ORGS_PAGE_SIZE)),
        Ok(org_page("b", ORGS_PAGE_SIZE)),
        Ok(org_page("c", 3)),
    ]);
    let orgs = fetch_viewer_orgs(&c).await.unwrap();
    assert_eq!(c.asked(), [1, 2, 3]);
    assert_eq!(orgs.len(), 2 * ORGS_PAGE_SIZE + 3);
    assert_eq!(orgs[ORGS_PAGE_SIZE].login, "b-0");
    assert_eq!(orgs.last().unwrap().login, "c-2");
}

#[tokio::test]
async fn an_exactly_full_page_is_followed_by_an_empty_one() {
    let c = Pages::new(vec![Ok(org_page("a", ORGS_PAGE_SIZE)), Ok(json!([]))]);
    assert_eq!(fetch_viewer_orgs(&c).await.unwrap().len(), ORGS_PAGE_SIZE);
    assert_eq!(c.asked(), [1, 2]);
    // A short first page stops at once.
    let c = Pages::new(vec![Ok(org_page("a", 1))]);
    assert_eq!(fetch_viewer_orgs(&c).await.unwrap().len(), 1);
    assert_eq!(c.asked(), [1]);
}

#[tokio::test]
async fn endless_full_pages_stop_at_the_page_cap() {
    let pages = (0..=MAX_ORG_PAGES + 2)
        .map(|i| Ok(org_page(&format!("p{i}"), ORGS_PAGE_SIZE)))
        .collect();
    let c = Pages::new(pages);
    assert!(matches!(
        fetch_viewer_orgs(&c).await,
        Err(GhError::Parse(_))
    ));
    let want: Vec<u32> = (1..=MAX_ORG_PAGES).collect();
    assert_eq!(c.asked(), want, "exactly MAX_ORG_PAGES pages are fetched");
    assert_eq!(MAX_ORG_PAGES, 10);
    // At the cap, a short last page still succeeds.
    let mut pages: Vec<_> = (1..MAX_ORG_PAGES)
        .map(|i| Ok(org_page(&format!("p{i}"), ORGS_PAGE_SIZE)))
        .collect();
    pages.push(Ok(org_page("last", 1)));
    let c = Pages::new(pages);
    let orgs = fetch_viewer_orgs(&c).await.unwrap();
    assert_eq!(
        orgs.len(),
        (MAX_ORG_PAGES as usize - 1) * ORGS_PAGE_SIZE + 1
    );
}

#[tokio::test]
async fn a_stuck_page_is_an_error_not_a_loop() {
    let same = org_page("a", ORGS_PAGE_SIZE);
    let c = Pages::new(vec![Ok(same.clone()), Ok(same.clone()), Ok(same)]);
    assert!(matches!(
        fetch_viewer_orgs(&c).await,
        Err(GhError::Parse(_))
    ));
    assert_eq!(c.asked(), [1, 2]);
}

#[tokio::test]
async fn an_oversized_page_is_a_parse_error() {
    let c = Pages::new(vec![Ok(org_page("a", ORGS_PAGE_SIZE + 1)), Ok(json!([]))]);
    assert!(matches!(
        fetch_viewer_orgs(&c).await,
        Err(GhError::Parse(_))
    ));
}

#[tokio::test]
async fn a_bad_later_page_or_gh_error_fails_the_whole_fetch() {
    let bad = Pages::new(vec![Ok(org_page("a", ORGS_PAGE_SIZE)), Ok(json!([null]))]);
    assert!(matches!(
        fetch_viewer_orgs(&bad).await,
        Err(GhError::Parse(_))
    ));
    for e in [
        GhError::RateLimited { reset: 9 },
        GhError::NotAuthenticated,
        GhError::Network("down".into()),
    ] {
        let c = Pages::new(vec![Ok(org_page("a", ORGS_PAGE_SIZE)), Err(e.clone())]);
        assert_eq!(fetch_viewer_orgs(&c).await, Err(e));
    }
}

// --- S5 clause 1 (#50): the page-size constant and the endpoint's per_page never differ ---

/// The `per_page` value an org endpoint asks for, read from its query.
fn per_page_of(ep: &str) -> usize {
    let (_, query) = ep.split_once('?').expect("org endpoint has a query");
    let vals: Vec<&str> = query
        .split('&')
        .filter_map(|kv| kv.strip_prefix("per_page="))
        .collect();
    assert_eq!(vals.len(), 1, "exactly one per_page in {ep}");
    vals[0].parse().expect("per_page is a number")
}

#[test]
fn clause1_page_size_constant_matches_endpoint_per_page() {
    // The pinned first-page endpoint and every built page ask for exactly
    // ORGS_PAGE_SIZE orgs, so "a full page" means what GitHub was asked for.
    assert_eq!(per_page_of(ORGS_FIRST_PAGE), ORGS_PAGE_SIZE);
    for p in 1..=MAX_ORG_PAGES {
        let args = orgs_page_args(p).unwrap();
        assert_eq!(per_page_of(&args[1]), ORGS_PAGE_SIZE, "page {p}");
    }
    // And that size is GitHub's maximum for this endpoint, the value the
    // allow-list pins (a larger size would be silently capped server-side).
    assert_eq!(ORGS_PAGE_SIZE, 100);
}

#[tokio::test]
async fn clause1_a_page_of_endpoint_per_page_orgs_is_followed() {
    // A page exactly as large as the endpoint's per_page is a full page:
    // pagination must ask for the next one.
    let n = per_page_of(ORGS_FIRST_PAGE);
    let c = Pages::new(vec![Ok(org_page("a", n)), Ok(org_page("b", 1))]);
    assert_eq!(fetch_viewer_orgs(&c).await.unwrap().len(), n + 1);
    assert_eq!(c.asked(), [1, 2]);
}

// --- S5 clause 2 (#50): dot-segment paths into user/orgs are refused ---

#[test]
fn clause2_dot_segment_paths_into_user_orgs_are_refused() {
    let bad = [
        "api x/../user/orgs",
        "api x/../user/orgs?per_page=100",
        "api x/../user/orgs?per_page=100&page=2",
        "api x/y/../../user/orgs?per_page=100",
        "api repos/../user/orgs?per_page=100",
        "api x/../users/octocat/orgs",
        "api x\\..\\user\\orgs?per_page=100",
        "api X/../USER/ORGS?per_page=100",
        "api ./x/../user/orgs?per_page=100",
        "api https://api.github.com/x/../user/orgs?per_page=100",
        "api --hostname github.com x/../user/orgs?per_page=100&page=2",
    ];
    for s in bad {
        assert!(!allowed(s), "{s} must be refused");
    }
    // The pinned shapes themselves still pass.
    assert!(allowed("api user/orgs?per_page=100"));
    assert!(allowed("api user/orgs?per_page=100&page=2"));
}

// --- H6 clause 3 (#50): the README's org recording command is shell-safe as written ---

/// Split one POSIX shell line into words, honouring single quotes, double
/// quotes and backslashes. Returns the words and every character that was
/// left unquoted (outside quotes and not escaped), in order.
fn shell_words(line: &str) -> (Vec<String>, Vec<char>) {
    let mut words = Vec::new();
    let mut bare = Vec::new();
    let mut cur = String::new();
    let mut in_word = false;
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match c {
            '\'' => {
                in_word = true;
                for q in chars.by_ref() {
                    if q == '\'' {
                        break;
                    }
                    cur.push(q);
                }
            }
            '"' => {
                in_word = true;
                while let Some(q) = chars.next() {
                    match q {
                        '"' => break,
                        '\\' => cur.push(chars.next().unwrap_or('\\')),
                        // `$` and backquote still expand inside double quotes.
                        '$' | '`' => {
                            bare.push(q);
                            cur.push(q);
                        }
                        _ => cur.push(q),
                    }
                }
            }
            '\\' => {
                in_word = true;
                if let Some(e) = chars.next() {
                    cur.push(e);
                }
            }
            ' ' | '\t' => {
                if in_word {
                    words.push(std::mem::take(&mut cur));
                    in_word = false;
                }
            }
            _ => {
                in_word = true;
                bare.push(c);
                cur.push(c);
            }
        }
    }
    if in_word {
        words.push(cur);
    }
    (words, bare)
}

/// The org recording command: the indented code line under the README's
/// "Viewer orgs (S5)" heading.
fn readme_org_command(readme: &str) -> String {
    let section = readme
        .split("\n## ")
        .find(|s| s.starts_with("Viewer orgs (S5)"))
        .expect("README has a Viewer orgs (S5) section");
    let cmds: Vec<&str> = section
        .lines()
        .filter(|l| l.starts_with("    gh "))
        .collect();
    assert_eq!(cmds.len(), 1, "one recording command in the S5 section");
    cmds[0].trim().to_string()
}

/// Characters a POSIX shell treats specially when unquoted (globs, control
/// operators, expansions, comments, history).
const SHELL_SPECIAL: &[char] = &[
    '&', ';', '|', '<', '>', '(', ')', '$', '`', '*', '?', '[', ']', '{', '}', '~', '#', '!', '\n',
];

/// Check a recording line: `gh <args...> > <file>` with no other unquoted
/// shell-special character; returns the gh argument words.
fn safe_recording_args(line: &str) -> Result<Vec<String>, String> {
    let (words, bare) = shell_words(line);
    let n = words.len();
    if n < 4 || words[0] != "gh" || words[n - 2] != ">" {
        return Err(format!("not `gh ... > file`: {words:?}"));
    }
    let specials: Vec<char> = bare
        .into_iter()
        .filter(|c| SHELL_SPECIAL.contains(c))
        .collect();
    if specials != ['>'] {
        return Err(format!("unquoted shell-special characters {specials:?}"));
    }
    if words[n - 1].chars().any(|c| SHELL_SPECIAL.contains(&c)) {
        return Err("odd output file name".into());
    }
    Ok(words[1..n - 2].to_vec())
}

#[test]
fn clause3_shell_safety_check_catches_the_unquoted_form() {
    // The check itself bites: the unquoted form #37's review flagged (where
    // `&` backgrounds gh and `?` globs) and other shell hazards fail it.
    for bad in [
        "gh api user/orgs?per_page=100&page=1 > user_orgs.json",
        "gh api user/orgs?per_page=100 > user_orgs.json",
        "gh api \"user/orgs?per_page=100&page=$P\" > user_orgs.json",
        "gh api 'user/orgs?per_page=100&page=1' > user_orgs.json; rm x",
        "gh api 'user/orgs?per_page=100&page=1' >> user_orgs.json",
        "gh api 'user/orgs?per_page=100&page=1'",
    ] {
        assert!(safe_recording_args(bad).is_err(), "{bad} must fail");
    }
    for good in [
        "gh api 'user/orgs?per_page=100&page=1' > user_orgs.json",
        "gh api \"user/orgs?per_page=100&page=1\" > user_orgs.json",
        "gh api user/orgs\\?per_page=100\\&page=1 > user_orgs.json",
    ] {
        assert_eq!(
            safe_recording_args(good).unwrap(),
            ["api", "user/orgs?per_page=100&page=1"],
            "{good}"
        );
    }
}

#[test]
fn clause3_readme_org_recording_command_is_shell_safe_as_written() {
    let readme = std::fs::read_to_string("tests/fixtures/README.md").unwrap();
    let line = readme_org_command(&readme);
    let args = safe_recording_args(&line).unwrap_or_else(|e| panic!("{line}: {e}"));
    // After the shell's quote removal gh gets exactly the built page-1 args,
    // which the allow-list permits, and the output is the committed fixture.
    assert_eq!(args, orgs_page_args(1).unwrap());
    allowlist::check(&args).expect("README command must be allow-listed");
    assert!(line.ends_with("> user_orgs.json"), "{line}");
}
