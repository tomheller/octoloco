//! Spawns `gh` with an argument array (R2): never a shell, never a string.

use super::{allowlist, error::GhError};
use tokio::process::Command;

/// Environment variables removed from the child, defined once. Confirmed
/// offline against gh 2.49.2 (fake token, dead proxy, no network):
/// - GH_HOST redirects every request (token included) to another host;
///   GH_ENTERPRISE_TOKEN / GITHUB_ENTERPRISE_TOKEN supply the credential
///   for that host; GH_REPO and GH_CONFIG_DIR change the target repo and
///   which stored credentials are used.
/// - GH_DEBUG / DEBUG make gh print request details to stderr.
///
///
/// GH_TOKEN and GITHUB_TOKEN (the user's github.com auth) pass through.
/// Proxy and CA variables are left alone: they are the user's own network
/// setup and requests stay TLS to api.github.com.
pub const SCRUBBED_ENV: &[&str] = &[
    "GH_HOST",
    "GH_REPO",
    "GH_ENTERPRISE_TOKEN",
    "GITHUB_ENTERPRISE_TOKEN",
    "GH_CONFIG_DIR",
    "GH_DEBUG",
    "DEBUG",
];

fn scrubbed(program: &str, args: &[String]) -> Command {
    let mut cmd = Command::new(program);
    cmd.args(args).kill_on_drop(true);
    for name in SCRUBBED_ENV {
        cmd.env_remove(name);
    }
    cmd
}

/// Build the command; the allow-list runs first. Args are passed verbatim
/// and the environment is scrubbed (values are never read or logged).
pub fn build(args: &[String]) -> Result<Command, GhError> {
    allowlist::check(args)?;
    Ok(scrubbed("gh", args))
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

    #[test]
    fn spawns_with_arg_array_only() {
        // A shell metacharacter stays one literal argument.
        let args: Vec<String> = ["api", "user; echo hi", "-X", "GET"]
            .map(String::from)
            .to_vec();
        let cmd = build(&args).expect("allowed");
        let std = cmd.as_std();
        assert_eq!(std.get_program(), "gh");
        let got: Vec<_> = std
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert_eq!(got, args);
    }

    #[test]
    fn refused_args_never_build() {
        let args: Vec<String> = ["pr", "merge", "1"].map(String::from).to_vec();
        assert!(matches!(build(&args), Err(GhError::Forbidden(_))));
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
    fn scrub_list_is_removed_on_built_command() {
        let args: Vec<String> = ["api", "user"].map(String::from).to_vec();
        let cmd = build(&args).expect("allowed");
        let envs: Vec<_> = cmd.as_std().get_envs().collect();
        for name in SCRUBBED_ENV {
            assert!(
                envs.iter().any(|(k, v)| *k == *name && v.is_none()),
                "{name} not removed"
            );
        }
        for keep in ["GH_TOKEN", "GITHUB_TOKEN", "HOME", "PATH"] {
            assert!(!envs.iter().any(|(k, _)| *k == keep), "{keep} touched");
        }
        assert_eq!(envs.len(), SCRUBBED_ENV.len(), "extra env changes");
        // Independent expectation: dropping any name from the list fails here.
        for req in [
            "GH_HOST",
            "GH_REPO",
            "GH_ENTERPRISE_TOKEN",
            "GITHUB_ENTERPRISE_TOKEN",
            "GH_CONFIG_DIR",
            "GH_DEBUG",
            "DEBUG",
        ] {
            assert!(SCRUBBED_ENV.contains(&req), "{req}");
        }
    }

    /// A real child: variables set in the parent do not reach it, others do.
    #[tokio::test]
    async fn parent_overrides_do_not_reach_child() {
        // SAFETY: test-only; names are unique to this test and no other
        // test reads them.
        unsafe {
            for n in SCRUBBED_ENV {
                std::env::set_var(n, "evil.example");
            }
            std::env::set_var("GH_TOKEN", "FAKE-not-a-token");
        }
        let out = scrubbed("env", &[]).output().await.expect("env runs");
        let text = String::from_utf8_lossy(&out.stdout).to_string();
        let names: Vec<&str> = text.lines().filter_map(|l| l.split('=').next()).collect();
        unsafe {
            for n in SCRUBBED_ENV {
                std::env::remove_var(n);
            }
            std::env::remove_var("GH_TOKEN");
        }
        for n in SCRUBBED_ENV {
            assert!(!names.contains(n), "{n} leaked to child");
        }
        assert!(names.contains(&"GH_TOKEN") && names.contains(&"PATH"));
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
