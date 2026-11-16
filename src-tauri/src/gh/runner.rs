//! Spawns `gh` with an argument array (R2): never a shell, never a string.

use super::{allowlist, error::GhError};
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

/// Applies the environment policy to a command. Takes no process state, so
/// tests can inject whatever "parent" environment they like on the command.
fn apply_env(cmd: &mut Command) {
    for name in SCRUBBED_ENV {
        cmd.env_remove(name);
    }
    for (k, v) in FORCED_ENV {
        cmd.env(k, v);
    }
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

fn scrubbed(program: &str, args: &[String]) -> Command {
    let mut cmd = Command::new(program);
    cmd.args(args).kill_on_drop(true);
    apply_env(&mut cmd);
    cmd
}

/// Build the command; the allow-list runs first, then the host is pinned
/// and the environment policy applied (values are never read or logged).
pub fn build(args: &[String]) -> Result<Command, GhError> {
    allowlist::check(args)?;
    Ok(scrubbed("gh", &pin(args)))
}

/// Run gh and return stdout. Stderr is mapped to errors, never logged.
pub async fn run(args: &[String]) -> Result<String, GhError> {
    let out = build(args)?.output().await.map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => GhError::GhMissing,
        _ => GhError::Network(e.kind().to_string()),
    })?;
    if out.status.success() {
        return String::from_utf8(out.stdout).map_err(|e| GhError::Parse(e.to_string()));
    }
    Err(classify(&String::from_utf8_lossy(&out.stderr)))
}

fn classify(stderr: &str) -> GhError {
    let s = stderr.to_ascii_lowercase();
    if s.contains("gh auth login") || s.contains("not logged in") {
        GhError::NotAuthenticated
    } else if s.contains("rate limit") {
        GhError::RateLimited { reset: 0 }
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
            (
                "dial tcp: no route",
                GhError::Network("dial tcp: no route".into()),
            ),
        ];
        for (s, want) in cases {
            assert_eq!(classify(s), want, "{s}");
        }
    }

    #[test]
    fn env_policy_on_built_command() {
        let cmd = build(&v(&["api", "user"])).expect("allowed");
        let envs: Vec<_> = cmd.as_std().get_envs().collect();
        for name in SCRUBBED_ENV {
            assert!(
                envs.iter().any(|(k, v)| *k == *name && v.is_none()),
                "{name} not removed"
            );
        }
        for (k, val) in FORCED_ENV {
            assert!(
                envs.iter()
                    .any(|(n, v)| *n == *k && v.is_some_and(|x| x == *val)),
                "{k}"
            );
        }
        for keep in [
            "GH_TOKEN",
            "GITHUB_TOKEN",
            "GH_CONFIG_DIR",
            "XDG_CONFIG_HOME",
            "HOME",
            "PATH",
        ] {
            assert!(!envs.iter().any(|(k, _)| *k == keep), "{keep} touched");
        }
        assert_eq!(envs.len(), SCRUBBED_ENV.len() + FORCED_ENV.len());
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

    /// A real child with an injected parent environment (set on the command
    /// itself, never process-wide): overrides are removed, plain-output
    /// variables forced, the user's own auth and config pass through.
    #[tokio::test]
    async fn injected_parent_env_is_filtered() {
        let mut cmd = Command::new("env");
        cmd.env_clear();
        for n in SCRUBBED_ENV {
            cmd.env(n, "evil.example");
        }
        cmd.env("NO_COLOR", "0").env("GH_PAGER", "less");
        cmd.env("GH_TOKEN", "FAKE")
            .env("GH_CONFIG_DIR", "/x")
            .env("PATH", "/usr/bin:/bin");
        apply_env(&mut cmd);
        let out = cmd.output().await.expect("env runs");
        let text = String::from_utf8_lossy(&out.stdout).to_string();
        let find = |k: &str| text.lines().find_map(|l| l.strip_prefix(&format!("{k}=")));
        for n in SCRUBBED_ENV {
            assert!(find(n).is_none(), "{n} leaked to child");
        }
        assert_eq!(find("NO_COLOR"), Some("1"));
        assert_eq!(find("GH_PAGER"), Some("cat"));
        assert_eq!(find("GH_TOKEN"), Some("FAKE"));
        assert_eq!(find("GH_CONFIG_DIR"), Some("/x"));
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
