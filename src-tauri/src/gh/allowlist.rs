//! Read-only allow-list for `gh` (Hard rule 1). Every invocation passes
//! through `check` before anything is spawned. Only known-good shapes are
//! accepted; everything else is rejected by default.

use super::{error::GhError, orgs};

fn deny<T>(why: &str) -> Result<T, GhError> {
    Err(GhError::Forbidden(why.to_string()))
}

/// Accepts exactly `gh auth status` and well-formed read-only `gh api` calls.
pub fn check(args: &[String]) -> Result<(), GhError> {
    let a: Vec<&str> = args.iter().map(String::as_str).collect();
    match a.as_slice() {
        ["auth", "status"] => Ok(()),
        // The pin, allowed narrowly: exactly this, nothing after it.
        ["auth", "status", "--hostname", h] if instance_ok(h) => Ok(()),
        // One account's token, for a call made as that account (read-only: it
        // prints the token to the app, never changes the active account).
        ["auth", "token", "--user", u] if super::accounts::account_login_ok(u) => Ok(()),
        ["auth", "token", "--hostname", h, "--user", u]
            if instance_ok(h) && super::accounts::account_login_ok(u) =>
        {
            Ok(())
        }
        ["api", rest @ ..] => check_api(rest),
        _ => deny("command is not on the allow-list"),
    }
}

/// The arguments every write runs with: the request body comes on stdin.
pub const WRITE_ARGS: &[&str] = &["api", "graphql", "--input", "-"];

/// The other door (R5): exactly [`WRITE_ARGS`], with a body that holds one of
/// the review mutations word for word and its variables, and nothing else.
/// `check` never accepts these arguments.
pub fn check_write(args: &[String], body: &serde_json::Value) -> Result<(), GhError> {
    if args != WRITE_ARGS {
        return deny("not the arguments of a write");
    }
    let Some(o) = body.as_object() else {
        return deny("a write without a body");
    };
    let known = o
        .get("query")
        .and_then(serde_json::Value::as_str)
        .is_some_and(|q| super::review_write::MUTATIONS.contains(&q));
    if !known || o.len() != 2 || !o.get("variables").is_some_and(|v| v.is_object()) {
        return deny("not one of the review mutations");
    }
    Ok(())
}

/// Flags that take a value we do not need to inspect.
const VALUE_FLAGS: &[&str] = &[
    "-H",
    "--header",
    "-q",
    "--jq",
    "-t",
    "--template",
    "-p",
    "--preview",
    "--hostname",
    "--cache",
];
/// Flags that take no value.
const BOOL_FLAGS: &[&str] = &[
    "-i",
    "--include",
    "--paginate",
    "--slurp",
    "--silent",
    "--verbose",
];

fn check_api(rest: &[&str]) -> Result<(), GhError> {
    let mut endpoint: Option<&str> = None;
    let mut raw: Vec<&str> = Vec::new();
    let mut typed: Vec<&str> = Vec::new();
    let mut i = 0;
    while i < rest.len() {
        let tok = rest[i];
        i += 1;
        if !tok.starts_with('-') {
            if endpoint.replace(tok).is_some() {
                return deny("more than one gh api endpoint");
            }
            continue;
        }
        // Split `--flag=value`; short flags never carry an attached value.
        let (name, inline) = match tok.split_once('=') {
            Some((n, v)) if tok.starts_with("--") => (n, Some(v)),
            _ => (tok, None),
        };
        if BOOL_FLAGS.contains(&name) {
            if inline.is_some() {
                return deny("unexpected value on a boolean flag");
            }
            continue;
        }
        if !(VALUE_FLAGS.contains(&name)
            || matches!(
                name,
                "-X" | "--method" | "-f" | "--raw-field" | "-F" | "--field"
            ))
        {
            return deny("unknown or combined gh api flag");
        }
        let value = match inline {
            Some(v) => v,
            None => {
                let Some(v) = rest.get(i) else {
                    return deny("flag is missing its value");
                };
                i += 1;
                v
            }
        };
        match name {
            "-X" | "--method" if !value.eq_ignore_ascii_case("GET") => {
                return deny("non-GET gh api method");
            }
            "-H" | "--header" => check_header(value)?,
            "--hostname" if value.contains('%') || !instance_ok(value) => {
                return deny("host is not GitHub");
            }
            "-f" | "--raw-field" => raw.push(value),
            "-F" | "--field" => typed.push(value),
            _ => {}
        }
    }
    let Some(ep) = endpoint else {
        return deny("gh api without an endpoint");
    };
    check_endpoint(ep)?;
    if targets_user_orgs(ep) {
        return check_user_orgs(rest, ep);
    }
    if ep.trim_start_matches('/') != "graphql" {
        if !raw.is_empty() || !typed.is_empty() {
            return deny("-f/-F fields imply POST");
        }
        return Ok(());
    }
    check_graphql(&raw, &typed)
}

/// True when `ep` names the viewer's-orgs family in any spelling: any case,
/// a full https URL, extra or `.`/`..` segments, `users/<x>/orgs`, a query
/// or fragment. Such an endpoint must then be one exact pinned shape.
fn targets_user_orgs(ep: &str) -> bool {
    let lower = ep.to_ascii_lowercase();
    let path = match lower.strip_prefix("https://") {
        Some(rest) => rest.split_once('/').map_or("", |(_, p)| p),
        None => lower.as_str(),
    };
    let path = path.split(['?', '#']).next().unwrap_or("");
    let mut segs: Vec<&str> = Vec::new();
    for seg in path.split(['/', '\\']) {
        match seg {
            "" | "." => {}
            ".." => {
                segs.pop();
            }
            s => segs.push(s),
        }
    }
    matches!(segs.first(), Some(&"user") | Some(&"users")) && segs.contains(&"orgs")
}

/// The viewer's orgs are read only as `user/orgs?per_page=100` or
/// `user/orgs?per_page=100&page=N` (N in 1..=MAX_ORG_PAGES, digits, no
/// leading zero), with no flag at all except the pinned
/// `--hostname github.com` the runner inserts. gh sends such an endpoint
/// verbatim as a GET to api.github.com (checked offline, gh 2.49.2).
fn check_user_orgs(rest: &[&str], ep: &str) -> Result<(), GhError> {
    let shape_ok = match rest {
        [e] => *e == ep,
        ["--hostname", h, e] => instance_ok(h) && *e == ep,
        _ => false,
    };
    if !shape_ok {
        return deny("user/orgs takes no flags");
    }
    if ep == orgs::ORGS_FIRST_PAGE {
        return Ok(());
    }
    let page = ep
        .strip_prefix(orgs::ORGS_FIRST_PAGE)
        .and_then(|t| t.strip_prefix("&page="));
    match page {
        Some(n) if orgs::page_number_ok(n) => Ok(()),
        _ => deny("user/orgs is not a pinned page shape"),
    }
}

/// Method-override and credential headers could change the verb or leak auth.
fn check_header(h: &str) -> Result<(), GhError> {
    let name = h
        .split(':')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if name.contains("method") || name == "authorization" {
        return deny("method-override or authorization header");
    }
    Ok(())
}

/// A strict DNS name: only [a-z0-9.-], no empty label (so no leading,
/// trailing or doubled dot) and no label starting or ending with '-'.
fn strict_dns(h: &str) -> bool {
    !h.is_empty()
        && h.split('.').all(|l| {
            !l.is_empty()
                && !l.starts_with('-')
                && !l.ends_with('-')
                && l.bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
        })
}

/// Only exactly github.com or api.github.com (single account in v1).
/// The host is lower-cased first; anything that is not a strict DNS name
/// (`?`, `#`, `;`, `@`, `:`, `%`, spaces ...) is refused before comparing.
fn host_ok(h: &str) -> bool {
    let h = h.to_ascii_lowercase();
    strict_dns(&h) && matches!(h.as_str(), "github.com" | "api.github.com")
}

/// `--hostname` names the GitHub *instance*: gh prepends `api.` to it, so
/// only exactly github.com (any case) is allowed; api.github.com would
/// become api.api.github.com.
fn instance_ok(h: &str) -> bool {
    let h = h.to_ascii_lowercase();
    strict_dns(&h) && h == "github.com"
}

fn check_endpoint(ep: &str) -> Result<(), GhError> {
    let lower = ep.to_ascii_lowercase();
    // Structural rule: no percent-encoding at all (any encoding of `_method`
    // decodes server-side), and never the literal `_method` in any case.
    if lower.contains('%') || lower.contains("_method") {
        return deny("percent-encoding or _method in endpoint");
    }
    // Only https URLs (scheme compared on the lower-cased string, so
    // HTTP:// and Http:// are caught too): never send a token over plain http.
    if let Some(rest) = lower.strip_prefix("https://") {
        let host = rest.split(['/', '?', '#']).next().unwrap_or("");
        if !host_ok(host) {
            return deny("host is not GitHub");
        }
    } else if lower.contains("://") {
        return deny("only https URLs are allowed");
    }
    Ok(())
}

/// GraphQL is POST on the wire but read-only here: one inline query, no files.
fn check_graphql(raw: &[&str], typed: &[&str]) -> Result<(), GhError> {
    let key = |f: &str| f.split_once('=').map(|(k, _)| k.to_string());
    let mut queries = Vec::new();
    for f in raw.iter().chain(typed) {
        let Some((k, v)) = f.split_once('=') else {
            return deny("graphql field without a value");
        };
        if v.starts_with('@') {
            return deny("graphql field reads a file");
        }
        if k == "query" {
            queries.push(*f);
        }
    }
    if typed.iter().any(|f| key(f).as_deref() == Some("query")) {
        return deny("graphql query must be an inline -f field");
    }
    let [q] = queries.as_slice() else {
        return deny("graphql needs exactly one inline query");
    };
    if q.to_ascii_lowercase().contains("mutation") {
        return deny("graphql mutation");
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn v(s: &str) -> Vec<String> {
        s.split_whitespace().map(String::from).collect()
    }

    /// Every shape the allow-list is tested on; `runner` iterates the
    /// accepted ones so no accepted shape can be built unpinned.
    pub(crate) const CASES: &[(&str, bool)] = &[
        // accepted
        ("auth status", true),
        ("auth status --hostname github.com", true),
        ("auth status --hostname GITHUB.COM", true),
        ("auth status --hostname evil.example", false),
        ("auth status --hostname api.github.com", false),
        ("auth status --hostname github.com --show-token", false),
        ("auth status --show-token --hostname github.com", false),
        ("auth status --hostname=github.com", false),
        ("auth status --hostname", false),
        ("api user", true),
        ("api rate_limit", true),
        ("api user/teams", true),
        ("api -X GET user", true),
        ("api --method=gEt user", true),
        ("api --method get user", true),
        ("api -H Accept:x --jq .login user", true),
        ("api --paginate -i user/teams", true),
        ("api graphql -f query=query{viewer{login}}", true),
        ("api graphql -F n=1 -f query=query{viewer{login}}", true),
        // methods
        ("api -X POST repos/a/b/issues", false),
        ("api -xpost repos/a/b/issues", false),
        ("api -XPOST repos/a/b/issues", false),
        ("api -XDELETE repos/a/b", false),
        ("api --method=POST repos/a/b", false),
        ("api --method post repos/a/b", false),
        ("api --method PATCH repos/a/b", false),
        ("api --method=PUT repos/a/b", false),
        ("api -iXPOST repos/a/b/issues", false),
        ("api -iX POST repos/a/b/issues", false),
        ("api -XGET user", false),
        // overrides and hosts
        ("api -H X-HTTP-Method-Override:POST user", false),
        ("api --header x-http-method:DELETE user", false),
        ("api -H X-Method-Override:PUT user", false),
        ("api --header=x-method-override:PATCH user", false),
        ("api -H Authorization:token user", false),
        ("api user?_method=POST", false),
        ("api user?a=1&_METHOD=DELETE", false),
        ("api user?%5Fmethod=POST", false),
        ("api user?%5fMETHOD=POST", false),
        ("api user?_m%65thod=POST", false),
        ("api user?%5F%6Dethod=POST", false),
        ("api user?%5F%6D%65%74%68%6F%64=POST", false),
        ("api user?%255Fmethod=POST", false),
        ("api user?a=1;_method=POST", false),
        ("api user?a=1+_method=POST", false),
        ("api user#_method=POST", false),
        ("api https://api.github.com/user?%5Fmethod=POST", false),
        ("api graphql?%5Fmethod=POST -f query=query{a}", false),
        ("api --hostname github%2Ecom user", false),
        ("api user/teams?per_page=100", true),
        ("api user/teams?per_page=100&page=2", true),
        ("api http://api.github.com/user", false),
        ("api HTTP://api.github.com/user", false),
        ("api Http://api.github.com/user", false),
        ("api HTTPS://API.GITHUB.COM/user", true),
        ("api https://evil.com/user", false),
        ("api https://github.com@evil.com/user", false),
        ("api https://api.github.com.evil.com/user", false),
        ("api ftp://github.com/user", false),
        ("api --hostname evil.com user", false),
        ("api --hostname=evil.com user", false),
        ("api https://api.github.com/user", true),
        ("api --hostname github.com user", true),
        ("api --hostname acme.ghe.com user", false),
        ("api --hostname api.github.com user", false),
        ("api --hostname=api.github.com user", false),
        ("api --hostname Api.GitHub.Com user", false),
        ("api --hostname=API.GITHUB.COM user", false),
        ("api user --hostname api.github.com", false),
        ("api user --hostname=api.github.com", false),
        ("api user --hostname Api.GitHub.Com", false),
        ("api --hostname gist.github.com user", false),
        ("api --hostname uploads.github.com user", false),
        ("api --hostname x.github.com user", false),
        ("api user --hostname github.com", true),
        ("api user --hostname=GITHUB.COM", true),
        ("api --hostname GITHUB.COM user", true),
        ("api --hostname=GitHub.com user", true),
        ("api --hostname foo.github.com user", false),
        ("api --hostname evil.example?.github.com user", false),
        ("api --hostname=evil.example?.github.com user", false),
        ("api --hostname evil.example#.github.com user", false),
        ("api --hostname=evil.example#.github.com user", false),
        ("api --hostname evil.example;.github.com user", false),
        ("api --hostname=evil.example;.github.com user", false),
        ("api --hostname ?x.ghe.com user", false),
        ("api --hostname=?x.ghe.com user", false),
        ("api --hostname .github.com user", false),
        ("api --hostname=.github.com user", false),
        ("api --hostname github.com. user", false),
        ("api --hostname github.com:443 user", false),
        ("api --hostname evilgithub.com user", false),
        ("api --hostname=evilgithub.com user", false),
        ("api --hostname evil.ghe.com user", false),
        ("api --hostname github.com.evil.example user", false),
        ("api --hostname=github.com.evil.example user", false),
        ("api https://evil.example?.github.com/user", false),
        ("api https://evil.example#.github.com/user", false),
        ("api https://evil.example;.github.com/user", false),
        ("api https://evilgithub.com/user", false),
        ("api https://evil.ghe.com/user", false),
        ("api https://evil.example@api.github.com/user", false),
        ("api https://api.github.com:443/user", false),
        ("api https://.github.com/user", false),
        ("api https://foo.github.com/user", false),
        ("api https://github.com?x=1", true),
        ("api https://api.github.com#frag", true),
        ("api https://api.github.com;x/user", false),
        ("api https://github.com/user", true),
        ("api -H Accept:application/json user", true),
        // fields and bodies on REST
        ("api repos/a/b/issues -f title=x", false),
        ("api repos/a/b/issues -F title=x", false),
        ("api repos/a/b/issues --field title=x", false),
        ("api repos/a/b/issues --raw-field title=x", false),
        ("api repos/a/b/issues -ftitle=x", false),
        ("api -H graphql repos/a/b/issues -f title=x", false),
        ("api --jq graphql repos/a/b/issues -F title=x", false),
        ("api user --input body.json", false),
        ("api repos/a/b/issues --input=b.json", false),
        ("api user --input", false),
        ("api graphql --input -", false),
        ("api user --bogus", false),
        ("api user -H", false),
        ("api user other", false),
        ("api", false),
        // graphql
        ("api graphql -f query=mutation{x}", false),
        ("api graphql -f query=MuTaTiOn{x}", false),
        ("api graphql -f query=#mutation query{a}", false),
        ("api graphql -f query=fragment_on_X_mutation{a}", false),
        ("api graphql -F query=@m.graphql", false),
        ("api graphql -f query=@m.graphql", false),
        ("api graphql -F query=query{a}", false),
        ("api graphql -f query=query{a} -f n=@f", false),
        ("api graphql -f n=1", false),
        ("api graphql", false),
        ("api graphql -f query=query{a} -f query=query{b}", false),
        // commands
        ("pr merge 1", false),
        ("pr comment 1", false),
        ("issue create", false),
        ("repo delete a/b", false),
        ("auth token", false),
        ("auth login", false),
        ("auth status --show-token", false),
        ("auth status -t", false),
        ("auth status; rm", false),
        ("", false),
        // --hostname (and --hostname=x) as the VALUE of another flag.
        ("api -t --hostname user", true),
        ("api --template --hostname user", true),
        ("api -q --hostname user", true),
        ("api --jq --hostname=x user", true),
        ("api -p --hostname user", true),
        ("api --preview --hostname=x user", true),
        ("api -H --hostname user", true),
        ("api --header --hostname=x user", true),
        ("api --cache --hostname user", true),
        ("api user -q --hostname", true),
        ("api user --jq --hostname=x", true),
        (
            "api graphql -f query=query{viewer{login}} -F --hostname=x",
            true,
        ),
        (
            "api graphql -f query=query{viewer{login}} -f --hostname=x",
            true,
        ),
        (
            "api graphql -f query=query{viewer{login}} -q --hostname",
            true,
        ),
        (
            "api graphql -f query=query{viewer{login}} --jq --hostname=x",
            true,
        ),
        (
            "api graphql -f query=query{viewer{login}} --hostname github.com",
            true,
        ),
        (
            "api graphql -f query=query{viewer{login}} -f --hostname",
            false,
        ),
        ("api --hostname --hostname user", false),
        ("api -X --hostname user", false),
    ];

    #[test]
    fn table() {
        let cases = CASES;
        for (cmd, ok) in cases {
            assert_eq!(check(&v(cmd)).is_ok(), *ok, "{cmd}");
        }
    }

    #[test]
    fn spaces_in_query_are_one_arg() {
        let a: Vec<String> = ["api", "graphql", "-f", "query=query { viewer { login } }"]
            .map(String::from)
            .to_vec();
        assert!(check(&a).is_ok());
        let a: Vec<String> = ["api", "graphql", "-f", "query=# x\nmutation { a }"]
            .map(String::from)
            .to_vec();
        assert!(check(&a).is_err());
    }
}
