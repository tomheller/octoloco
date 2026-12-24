//! The gh accounts signed in on github.com, and calls made as one of them.
//!
//! gh has one active account at a time and `gh api` cannot pick another per
//! call, so a call "as" an account runs with that account's token in the
//! child's `GH_TOKEN`. The token is read with `gh auth token --user <login>`,
//! lives only in memory in a [`Token`], and is never logged, stored, put on a
//! command line or printed (its `Debug` is redacted and it has no `Display`).

use super::{
    client::GhClient,
    error::GhError,
    orgs::{self, OrgsClient},
    runner,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use specta::Type;
use std::{collections::HashMap, ffi::OsString};

/// An account login: a GitHub login, or an Enterprise Managed User login
/// (`handle_shortcode`, which has an underscore).
pub fn account_login_ok(s: &str) -> bool {
    crate::db::discovery::is_account_login(s)
}

/// One signed-in gh account.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct GhAccount {
    pub login: String,
    /// The account gh itself uses for plain `gh` commands.
    pub active: bool,
}

/// Reads the accounts out of `gh auth status` text: a `Logged in to
/// github.com account <login>` line starts one, a following
/// `Active account: true|false` line marks it. Tokens are never read.
pub fn parse_accounts(auth_status: &str) -> Vec<GhAccount> {
    let mut out: Vec<GhAccount> = Vec::new();
    for line in auth_status.lines() {
        if let Some(rest) = line.split("Logged in to github.com account ").nth(1) {
            let login = rest.split_whitespace().next().unwrap_or("");
            if account_login_ok(login) && !out.iter().any(|a| a.login.eq_ignore_ascii_case(login)) {
                out.push(GhAccount {
                    login: login.to_string(),
                    active: false,
                });
            }
        } else if let Some(v) = line.split("Active account:").nth(1)
            && let Some(last) = out.last_mut()
        {
            last.active = v.trim() == "true";
        }
    }
    // A single account with no marker line is the active one.
    if out.len() == 1 {
        out[0].active = true;
    }
    out
}

/// An account's token: in memory only. No `Display`, redacted `Debug`.
#[derive(Clone)]
pub struct Token(String);

impl std::fmt::Debug for Token {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Token(<redacted>)")
    }
}

impl Token {
    /// The raw value, for putting in a child's environment only.
    pub fn expose(&self) -> &str {
        &self.0
    }

    /// Wraps stdout of `gh auth token`: trimmed, one printable line.
    pub fn from_stdout(out: &str) -> Result<Self, GhError> {
        let t = out.trim();
        if t.is_empty() || t.chars().any(|c| c.is_control() || c.is_whitespace()) {
            // The message names no part of the value.
            return Err(GhError::Parse("no usable token".into()));
        }
        Ok(Self(t.to_string()))
    }
}

/// The exact args that read one account's token.
pub fn token_args(login: &str) -> Vec<String> {
    ["auth", "token", "--user", login]
        .iter()
        .map(|s| s.to_string())
        .collect()
}

/// The login as gh spells it. The database keeps logins lower-cased, but gh
/// looks an account up case-sensitively, so `gh auth token --user tomwork`
/// fails for an account gh knows as `TomWork`.
pub fn canonical_login(auth_status: &str, login: &str) -> String {
    parse_accounts(auth_status)
        .into_iter()
        .find(|a| a.login.eq_ignore_ascii_case(login))
        .map_or_else(|| login.to_string(), |a| a.login)
}

/// Reads one account's token through gh, under the casing gh knows it by.
pub async fn fetch_token(login: &str) -> Result<Token, GhError> {
    let parent: HashMap<OsString, OsString> = crate::platform::child_parent_env();
    let status = runner::run_env(&["auth".to_string(), "status".to_string()], parent.clone())
        .await
        .unwrap_or_default();
    fetch_token_env(&canonical_login(&status, login), parent).await
}

pub(crate) async fn fetch_token_env(
    login: &str,
    parent: HashMap<OsString, OsString>,
) -> Result<Token, GhError> {
    Token::from_stdout(&runner::run_env(&token_args(login), parent).await?)
}

/// The signed-in accounts, from `gh auth status`.
pub async fn list_accounts<C: GhClient>(c: &C) -> Result<Vec<GhAccount>, GhError> {
    Ok(parse_accounts(&c.auth_status().await?))
}

/// A gh client that runs every call as one account.
#[derive(Clone)]
pub struct AccountGhClient {
    token: Token,
}

impl AccountGhClient {
    pub fn new(token: Token) -> Self {
        Self { token }
    }

    /// The parent environment for a call: the process's, plus this
    /// account's token (the runner passes `GH_TOKEN` through).
    fn env(&self) -> HashMap<OsString, OsString> {
        let mut e: HashMap<OsString, OsString> = crate::platform::child_parent_env();
        e.insert("GH_TOKEN".into(), self.token.0.clone().into());
        e
    }
}

impl GhClient for AccountGhClient {
    async fn auth_status(&self) -> Result<String, GhError> {
        super::client::real_auth_status(self.env()).await
    }
    async fn viewer(&self) -> Result<Value, GhError> {
        super::client::real_viewer(self.env()).await
    }
    async fn graphql(&self, query: &str, vars: &[(&str, &str)]) -> Result<Value, GhError> {
        super::client::real_graphql(query, vars, self.env()).await
    }
    async fn graphql_partial(&self, query: &str, vars: &[(&str, &str)]) -> Result<Value, GhError> {
        super::client::real_graphql_partial(query, vars, self.env()).await
    }
    async fn rate_limit(&self) -> Result<Value, GhError> {
        super::client::real_rate_limit(self.env()).await
    }
    async fn write(&self, op: &super::review_write::ReviewMutation) -> Result<Value, GhError> {
        super::client::real_write(op, self.env()).await
    }
    async fn my_teams(&self, page: u32) -> Result<Value, GhError> {
        super::client::real_my_teams(page, self.env()).await
    }
}

impl OrgsClient for AccountGhClient {
    async fn viewer_orgs_page(&self, page: u32) -> Result<Value, GhError> {
        let out = runner::run_env(&orgs::orgs_page_args(page)?, self.env()).await?;
        serde_json::from_str(&out).map_err(|e| GhError::Parse(e.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TWO: &str = "github.com\n  ✓ Logged in to github.com account tomheller (/home/tom/.config/gh/hosts.yml)\n  - Active account: true\n  - Git operations protocol: https\n  - Token: gho_************************************\n  - Token scopes: 'repo'\n\n  ✓ Logged in to github.com account tom-work (/home/tom/.config/gh/hosts.yml)\n  - Active account: false\n  - Token: gho_************************************\n";

    #[test]
    fn accounts_are_read_with_the_active_one_marked() {
        assert_eq!(
            parse_accounts(TWO),
            vec![
                GhAccount {
                    login: "tomheller".into(),
                    active: true
                },
                GhAccount {
                    login: "tom-work".into(),
                    active: false
                },
            ]
        );
    }

    #[test]
    fn a_single_account_without_a_marker_is_active_and_junk_is_ignored() {
        let one = "github.com\n  ✓ Logged in to github.com account solo (keyring)\n";
        assert_eq!(
            parse_accounts(one),
            vec![GhAccount {
                login: "solo".into(),
                active: true
            }]
        );
        assert!(parse_accounts("You are not logged into any GitHub hosts.").is_empty());
        assert!(parse_accounts("Logged in to github.com account bad;login").is_empty());
    }

    #[test]
    fn the_login_is_spelled_the_way_gh_knows_it() {
        let text =
            "  ✓ Logged in to github.com account TomWork (keyring)\n  - Active account: false\n";
        assert_eq!(canonical_login(text, "tomwork"), "TomWork");
        // Unknown or unreadable: unchanged, so the call fails the way it did.
        assert_eq!(canonical_login(text, "other"), "other");
        assert_eq!(canonical_login("", "tomwork"), "tomwork");
    }

    #[test]
    fn enterprise_managed_user_logins_with_an_underscore_are_accounts() {
        let text = "  ✓ Logged in to github.com account jane-doe_acme (keyring)\n  - Active account: false\n";
        assert_eq!(parse_accounts(text)[0].login, "jane-doe_acme");
        assert!(crate::gh::allowlist::check(&token_args("jane-doe_acme")).is_ok());
        for bad in ["a_b_c", "_x", "x_", "a b", "a;b", "x_y-z"] {
            assert!(!account_login_ok(bad), "{bad}");
            assert!(
                crate::gh::allowlist::check(&token_args(bad)).is_err(),
                "{bad}"
            );
        }
    }

    #[test]
    fn a_token_is_never_printed() {
        let t = Token::from_stdout("gho_secret123\n").unwrap();
        assert!(!format!("{t:?}").contains("secret"));
        assert!(Token::from_stdout("").is_err());
        assert!(Token::from_stdout("two words").is_err());
        let e = Token::from_stdout("a b").unwrap_err();
        assert!(!format!("{e:?}").contains("a b"));
    }

    #[test]
    fn the_token_call_is_allowed_only_in_its_one_shape() {
        use crate::gh::allowlist::check;
        let v = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(check(&token_args("tom-work")).is_ok());
        assert!(
            check(&v(&[
                "auth",
                "token",
                "--hostname",
                "github.com",
                "--user",
                "tom-work"
            ]))
            .is_ok()
        );
        for bad in [
            v(&["auth", "token"]),
            v(&["auth", "token", "--user", "a;b"]),
            v(&["auth", "token", "--user", "x", "--insecure-storage"]),
            v(&["auth", "token", "--hostname", "evil.com", "--user", "x"]),
            v(&["auth", "login"]),
            v(&["auth", "switch", "--user", "x"]),
            v(&["auth", "refresh"]),
        ] {
            assert!(check(&bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn the_account_client_puts_its_token_in_gh_token_only() {
        let c = AccountGhClient::new(Token::from_stdout("gho_abc").unwrap());
        let env = c.env();
        assert_eq!(
            env.get(&OsString::from("GH_TOKEN")),
            Some(&OsString::from("gho_abc"))
        );
        // And it reaches the child through the runner's environment policy.
        let child = runner::child_env(env);
        assert!(child.contains_key(&OsString::from("GH_TOKEN")));
    }
}
