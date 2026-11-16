//! Spawns `gh` with an argument array (R2): never a shell, never a string.

use super::{allowlist, error::GhError};
use tokio::process::Command;

/// Build the command; the allow-list runs first. Args are passed verbatim.
pub fn build(args: &[String]) -> Result<Command, GhError> {
    allowlist::check(args)?;
    let mut cmd = Command::new("gh");
    cmd.args(args).kill_on_drop(true);
    Ok(cmd)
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
        GhError::Network(s.lines().next().unwrap_or("").chars().take(120).collect())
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
}
