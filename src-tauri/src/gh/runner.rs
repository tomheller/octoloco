//! Spawns `gh` with an argument array (R2): never a shell, never a string.

use super::{allowlist, error::GhError};
use std::{
    collections::HashMap,
    ffi::{OsStr, OsString},
};
use tokio::process::Command;

/// The only host gh may talk to (single github.com account in v1).
pub const PINNED_HOST: &str = "github.com";

/// Variables removed from the child. Offline against gh 2.49.2 the host is
/// pinned with `--hostname github.com` on every call, so no variable or
/// config (GH_HOST, XDG_CONFIG_HOME, HOME, GH_CONFIG_DIR) can pick another
/// host. These are removed as defence in depth: GH_HOST and the enterprise
/// tokens/GH_REPO select other hosts or repos, GH_DEBUG/DEBUG make gh log
/// request details, GH_FORCE_TTY/CLICOLOR_FORCE colour JSON output.
/// GH_CONFIG_DIR is NOT scrubbed: the pin makes that unnecessary and a user
/// whose github.com login lives there must keep working.
pub const SCRUBBED_ENV: &[&str] = &[
    "GH_HOST",
    "GH_REPO",
    "GH_ENTERPRISE_TOKEN",
    "GITHUB_ENTERPRISE_TOKEN",
    "GH_DEBUG",
    "DEBUG",
    "GH_FORCE_TTY",
    "CLICOLOR_FORCE",
];

/// Variables set on the child so output is plain and never interactive.
pub const FORCED_ENV: &[(&str, &str)] = &[
    ("NO_COLOR", "1"),
    ("GH_PAGER", "cat"),
    ("GH_PROMPT_DISABLED", "1"),
    ("GH_NO_UPDATE_NOTIFIER", "1"),
];

/// The environment policy as a pure function of an explicit parent
/// environment: scrubbed names are dropped, plain-output values forced,
/// everything else (the user's own auth, config, proxy, PATH) passes
/// through. Tests inject the parent map; production passes the real one.
pub fn child_env(parent: HashMap<OsString, OsString>) -> HashMap<OsString, OsString> {
    let mut env: HashMap<OsString, OsString> = parent
        .into_iter()
        .filter(|(k, _)| !SCRUBBED_ENV.iter().any(|n| k == OsStr::new(n)))
        .collect();
    for (k, v) in FORCED_ENV {
        env.insert(OsString::from(k), OsString::from(v));
    }
    env
}

/// Pins the host unconditionally: `--hostname github.com` goes right after
/// `api` and right after `auth status`, with no detection of caller flags
/// (a `--hostname` token may be the value of another flag). gh keeps the
/// last real `--hostname`, and the allow-list forces any caller-given one to
/// be exactly github.com, so a duplicate is harmless.
fn pin(args: &[String]) -> Vec<String> {
    let host = ["--hostname".to_string(), PINNED_HOST.to_string()];
    let mut out = args.to_vec();
    match out.first().map(String::as_str) {
        Some("api") => {
            out.splice(1..1, host);
        }
        Some("auth") => {
            out.splice(2..2, host);
        }
        _ => {}
    }
    out
}

fn scrubbed(program: &str, args: &[String], parent: HashMap<OsString, OsString>) -> Command {
    let mut cmd = Command::new(program);
    cmd.args(args).kill_on_drop(true);
    cmd.env_clear().envs(child_env(parent));
    crate::platform::hide_window_tokio(&mut cmd);
    cmd
}

/// Build the command; the allow-list runs first, then the host is pinned
/// and the environment policy applied (values are never read or logged).
pub fn build(args: &[String]) -> Result<Command, GhError> {
    build_env(args, crate::platform::child_parent_env())
}

/// `build` with an explicit parent environment (tests put a fake `gh` first
/// on an injected PATH; the child's PATH is what `gh` is looked up on).
fn build_env(args: &[String], parent: HashMap<OsString, OsString>) -> Result<Command, GhError> {
    allowlist::check(args)?;
    Ok(scrubbed("gh", &pin(args), parent))
}

/// Run gh and return stdout. Stderr is mapped to errors, never logged.
pub async fn run(args: &[String]) -> Result<String, GhError> {
    run_env(args, crate::platform::child_parent_env()).await
}

/// `run` with an explicit parent environment: the same allow-list, pin and
/// environment policy, only the parent map is injected.
pub(crate) async fn run_env(
    args: &[String],
    parent: HashMap<OsString, OsString>,
) -> Result<String, GhError> {
    let out = spawn(args, parent).await?;
    if out.status.success() {
        return String::from_utf8(out.stdout).map_err(|e| GhError::Parse(e.to_string()));
    }
    Err(classify(&String::from_utf8_lossy(&out.stderr)))
}

/// `run_env` for `gh api graphql` callers that read partial data: gh exits
/// non-zero whenever the response carries an `errors` array (a null node
/// for a deleted PR included) but still prints the body on stdout. Such a
/// body, with at least one error in the array, is returned as-is for the
/// caller to classify; any other failure (an empty `errors` array included,
/// since it explains nothing) is classified from stderr exactly like
/// `run_env`.
pub(crate) async fn run_env_graphql_body(
    args: &[String],
    parent: HashMap<OsString, OsString>,
) -> Result<String, GhError> {
    let out = spawn(args, parent).await?;
    if out.status.success() {
        return String::from_utf8(out.stdout).map_err(|e| GhError::Parse(e.to_string()));
    }
    if let Ok(body) = std::str::from_utf8(&out.stdout)
        && is_graphql_error_body(body)
    {
        return Ok(body.to_string());
    }
    Err(classify(&String::from_utf8_lossy(&out.stderr)))
}

/// How long a write may take before its outcome counts as unknown.
const WRITE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);

/// Runs one of the review mutations (R5): its own allow-list, the same pin
/// and environment policy, and the body on stdin, so no comment ever shows in
/// a process list. A GraphQL error body comes back as a value.
pub(crate) async fn run_write(
    body: &serde_json::Value,
    parent: HashMap<OsString, OsString>,
) -> Result<String, GhError> {
    use tokio::io::AsyncWriteExt as _;
    let args: Vec<String> = allowlist::WRITE_ARGS
        .iter()
        .map(|s| s.to_string())
        .collect();
    allowlist::check_write(&args, body)?;
    let net = |e: std::io::Error| match e.kind() {
        std::io::ErrorKind::NotFound => GhError::GhMissing,
        _ => GhError::Network(e.kind().to_string()),
    };
    let mut child = scrubbed("gh", &pin(&args), parent)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(net)?;
    let text = body.to_string();
    if let Some(mut stdin) = child.stdin.take() {
        // A gh that quits early closes the pipe; its own message says why.
        let _ = stdin.write_all(text.as_bytes()).await;
    }
    let out = tokio::time::timeout(WRITE_TIMEOUT, child.wait_with_output())
        .await
        .map_err(|_| GhError::Network("timed out".into()))?
        .map_err(net)?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    if out.status.success() || is_graphql_error_body(&stdout) {
        return Ok(stdout.into_owned());
    }
    Err(classify(&String::from_utf8_lossy(&out.stderr)))
}

/// A JSON object carrying a non-empty `errors` array: GitHub's GraphQL
/// error body. An empty array names no error, so it is not one.
fn is_graphql_error_body(body: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(body)
        .ok()
        .is_some_and(|v| {
            v.get("errors")
                .and_then(serde_json::Value::as_array)
                .is_some_and(|errs| !errs.is_empty())
        })
}

async fn spawn(
    args: &[String],
    parent: HashMap<OsString, OsString>,
) -> Result<std::process::Output, GhError> {
    build_env(args, parent)?
        .output()
        .await
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => GhError::GhMissing,
            _ => GhError::Network(e.kind().to_string()),
        })
}

fn classify(stderr: &str) -> GhError {
    let s = stderr.to_ascii_lowercase();
    if s.contains("gh auth login") || s.contains("not logged in") {
        GhError::NotAuthenticated
    } else if s.contains("rate limit") {
        GhError::RateLimited { reset: 0 }
    } else if s.contains("saml") {
        // GitHub's sentence names a token, so it would be withheld below; the
        // detail sync needs to know that this is about one org's sign-on.
        GhError::Network("blocked by the organization's SAML sign-on".into())
    } else {
        // Never pass through anything that could carry a credential.
        let line = s.lines().next().unwrap_or("");
        let secret = ["token", "authorization", "bearer", "ghp_", "gho_"];
        if secret.iter().any(|w| s.contains(w)) {
            GhError::Network("gh failed (details withheld)".into())
        } else {
            GhError::Network(line.chars().take(120).collect())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    fn built_args(args: &[&str]) -> Vec<String> {
        let cmd = build(&v(args)).expect("allowed");
        cmd.as_std()
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn spawns_with_arg_array_only() {
        // A shell metacharacter stays one literal argument, after the pin.
        let got = built_args(&["api", "user; echo hi", "-X", "GET"]);
        assert_eq!(
            got,
            [
                "api",
                "--hostname",
                "github.com",
                "user; echo hi",
                "-X",
                "GET"
            ]
        );
        let cmd = build(&v(&["api", "user"])).expect("allowed");
        assert_eq!(cmd.as_std().get_program(), "gh");
    }

    #[test]
    fn every_call_is_pinned_to_github_com() {
        let cases: &[(&[&str], &[&str])] = &[
            (
                &["api", "user"],
                &["api", "--hostname", "github.com", "user"],
            ),
            (
                &["api", "rate_limit"],
                &["api", "--hostname", "github.com", "rate_limit"],
            ),
            (
                &["auth", "status"],
                &["auth", "status", "--hostname", "github.com"],
            ),
            (
                &["api", "user", "--hostname", "github.com"],
                &[
                    "api",
                    "--hostname",
                    "github.com",
                    "user",
                    "--hostname",
                    "github.com",
                ],
            ),
            (
                &["api", "--hostname=GITHUB.COM", "user"],
                &[
                    "api",
                    "--hostname",
                    "github.com",
                    "--hostname=GITHUB.COM",
                    "user",
                ],
            ),
            (
                &["api", "graphql", "-f", "query=query{a}"],
                &[
                    "api",
                    "--hostname",
                    "github.com",
                    "graphql",
                    "-f",
                    "query=query{a}",
                ],
            ),
        ];
        for (input, want) in cases {
            assert_eq!(built_args(input), *want, "{input:?}");
        }
    }

    /// Every shape the allow-list accepts in its own table must build
    /// pinned: host flag first, caller's arguments untouched after it.
    #[test]
    fn every_accepted_shape_builds_pinned() {
        let mut n = 0;
        for (cmd, ok) in allowlist::tests::CASES {
            if !*ok {
                continue;
            }
            n += 1;
            let input: Vec<&str> = cmd.split_whitespace().collect();
            let got = built_args(&input);
            let (head, rest) = if input[0] == "api" {
                (vec!["api", "--hostname", "github.com"], &input[1..])
            } else {
                (
                    vec!["auth", "status", "--hostname", "github.com"],
                    &input[2..],
                )
            };
            assert_eq!(got[..head.len()], head[..], "{cmd}");
            assert_eq!(got[head.len()..], rest[..], "{cmd}");
        }
        assert!(n > 30, "table unexpectedly small: {n}");
    }

    #[test]
    fn refused_args_never_build() {
        let cases: &[&[&str]] = &[
            &["pr", "merge", "1"],
            &["auth", "status", "--show-token"],
            &["auth", "status", "--hostname", "evil.example"],
            &["auth", "status", "--hostname", "github.com", "--show-token"],
            &["auth", "status", "-t"],
            &["api", "user", "--hostname", "evil.example"],
        ];
        for a in cases {
            assert!(matches!(build(&v(a)), Err(GhError::Forbidden(_))), "{a:?}");
        }
    }

    #[test]
    fn classify_table() {
        let cases = [
            (
                "To get started with GitHub CLI, please run: gh auth login",
                GhError::NotAuthenticated,
            ),
            ("API rate limit exceeded", GhError::RateLimited { reset: 0 }),
            // It names a token, yet says which org's sign-on is in the way.
            (
                "Resource protected by organization SAML enforcement. You must grant \
                 your OAuth token access to this organization.",
                GhError::Network("blocked by the organization's SAML sign-on".into()),
            ),
            (
                "dial tcp: no route",
                GhError::Network("dial tcp: no route".into()),
            ),
        ];
        for (s, want) in cases {
            assert_eq!(classify(s), want, "{s}");
        }
    }

    fn inject(pairs: &[(&str, &str)]) -> HashMap<OsString, OsString> {
        pairs
            .iter()
            .map(|(k, v)| (OsString::from(k), OsString::from(v)))
            .collect()
    }

    #[test]
    fn child_env_policy_table() {
        let mut parent = vec![
            ("GH_TOKEN", "FAKE"),
            ("GITHUB_TOKEN", "FAKE2"),
            ("GH_CONFIG_DIR", "/x"),
            ("XDG_CONFIG_HOME", "/y"),
            ("HOME", "/h"),
            ("PATH", "/usr/bin"),
            ("HTTPS_PROXY", "http://p"),
            ("PAGER", "less"),
            ("NO_COLOR", "0"),
            ("GH_PAGER", "less"),
        ];
        for n in SCRUBBED_ENV {
            parent.push((n, "evil.example"));
        }
        let got = child_env(inject(&parent));
        let find = |k: &str| got.get(OsStr::new(k)).and_then(|v| v.to_str());
        for n in SCRUBBED_ENV {
            assert!(find(n).is_none(), "{n} not removed");
        }
        for (k, v) in FORCED_ENV {
            assert_eq!(find(k), Some(*v), "{k}");
        }
        for (k, v) in [
            ("GH_TOKEN", "FAKE"),
            ("GITHUB_TOKEN", "FAKE2"),
            ("GH_CONFIG_DIR", "/x"),
            ("XDG_CONFIG_HOME", "/y"),
            ("HOME", "/h"),
            ("PATH", "/usr/bin"),
            ("HTTPS_PROXY", "http://p"),
            ("PAGER", "less"),
        ] {
            assert_eq!(find(k), Some(v), "{k} must pass through");
        }
        // Nothing else appears or disappears.
        assert_eq!(got.len(), 8 + FORCED_ENV.len());
        // Independent expectations: dropping any name fails here.
        for req in [
            "GH_HOST",
            "GH_REPO",
            "GH_ENTERPRISE_TOKEN",
            "GITHUB_ENTERPRISE_TOKEN",
            "GH_DEBUG",
            "DEBUG",
            "GH_FORCE_TTY",
            "CLICOLOR_FORCE",
        ] {
            assert!(SCRUBBED_ENV.contains(&req), "{req}");
        }
        for req in [
            "NO_COLOR",
            "GH_PAGER",
            "GH_PROMPT_DISABLED",
            "GH_NO_UPDATE_NOTIFIER",
        ] {
            assert!(FORCED_ENV.iter().any(|(k, _)| *k == req), "{req}");
        }
    }

    /// The command that build() makes carries the policy (the real parent
    /// environment is only read, never changed).
    #[test]
    fn built_command_applies_policy() {
        let cmd = build(&v(&["api", "user"])).expect("allowed");
        let envs: Vec<_> = cmd.as_std().get_envs().collect();
        for name in SCRUBBED_ENV {
            assert!(
                !envs.iter().any(|(k, v)| *k == *name && v.is_some()),
                "{name} set"
            );
        }
        for (k, val) in FORCED_ENV {
            assert!(
                envs.iter()
                    .any(|(n, v)| *n == *k && v.is_some_and(|x| x == *val)),
                "{k}"
            );
        }
    }

    /// A real child with an injected parent environment: overrides are
    /// removed, plain-output variables forced, the user's own auth passes.
    // Runs the Unix `env` program; on Windows the `env` found is Git's, which adds variables of its own.
    #[cfg(unix)]
    #[tokio::test]
    async fn injected_parent_env_is_filtered() {
        let mut parent = vec![
            ("NO_COLOR", "0"),
            ("GH_PAGER", "less"),
            ("PAGER", "less"),
            ("GH_TOKEN", "FAKE"),
            ("GH_CONFIG_DIR", "/x"),
            ("PATH", "/usr/bin:/bin"),
        ];
        for n in SCRUBBED_ENV {
            parent.push((n, "evil.example"));
        }
        let out = scrubbed("env", &[], inject(&parent))
            .output()
            .await
            .expect("env runs");
        let text = String::from_utf8_lossy(&out.stdout).to_string();
        let find = |k: &str| text.lines().find_map(|l| l.strip_prefix(&format!("{k}=")));
        for n in SCRUBBED_ENV {
            assert!(find(n).is_none(), "{n} leaked to child");
        }
        assert_eq!(find("NO_COLOR"), Some("1"));
        assert_eq!(find("GH_PAGER"), Some("cat"));
        assert_eq!(find("GH_TOKEN"), Some("FAKE"));
        assert_eq!(find("GH_CONFIG_DIR"), Some("/x"));
        // Exactly the injected, unscrubbed variables plus the forced ones:
        // nothing from the real process environment leaks in.
        let mut names: Vec<&str> = text.lines().filter_map(|l| l.split('=').next()).collect();
        names.sort_unstable();
        let mut want = vec![
            "GH_CONFIG_DIR",
            "GH_PAGER",
            "GH_TOKEN",
            "NO_COLOR",
            "PAGER",
            "PATH",
        ];
        want.extend(FORCED_ENV.iter().map(|(k, _)| *k));
        want.sort_unstable();
        want.dedup();
        assert_eq!(names, want);
    }

    #[test]
    fn classify_never_echoes_credentials() {
        let cases = [
            "> Authorization: token abc",
            "error: bad token ghp_123",
            "Bearer xyz",
        ];
        for c in cases {
            let e = classify(c);
            assert_eq!(
                e,
                GhError::Network("gh failed (details withheld)".into()),
                "{c}"
            );
        }
    }
}
