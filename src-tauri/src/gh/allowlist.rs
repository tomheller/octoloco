//! Read-only allow-list for `gh` (Hard rule 1). Every invocation passes
//! through `check` before anything is spawned.

use super::error::GhError;

fn deny<T>(why: &str) -> Result<T, GhError> {
    Err(GhError::Forbidden(why.to_string()))
}

/// Accepts only `gh auth status` and read-only `gh api` calls.
pub fn check(args: &[String]) -> Result<(), GhError> {
    let a: Vec<&str> = args.iter().map(String::as_str).collect();
    match a.as_slice() {
        ["auth", "status", rest @ ..] if rest.iter().all(|x| x.starts_with("--")) => Ok(()),
        ["api", rest @ ..] => check_api(rest),
        _ => deny("command is not on the allow-list"),
    }
}

fn check_api(rest: &[&str]) -> Result<(), GhError> {
    let mut endpoint: Option<&str> = None;
    let mut fields: Vec<&str> = Vec::new();
    let mut i = 0;
    while i < rest.len() {
        let x = rest[i];
        let next = rest.get(i + 1).copied().unwrap_or("");
        match x {
            "-X" | "--method" => {
                if !next.eq_ignore_ascii_case("GET") {
                    return deny("non-GET gh api method");
                }
                i += 1;
            }
            "-f" | "-F" | "--field" | "--raw-field" => {
                fields.push(next);
                i += 1;
            }
            "--input" => return deny("gh api --input implies a body"),
            _ if x.starts_with("--method=") => {
                if !x["--method=".len()..].eq_ignore_ascii_case("GET") {
                    return deny("non-GET gh api method");
                }
            }
            _ if x.starts_with("-X") && x.len() > 2 => {
                if !x[2..].eq_ignore_ascii_case("GET") {
                    return deny("non-GET gh api method");
                }
            }
            _ if x.starts_with("-f") || x.starts_with("-F") => fields.push(&x[2..]),
            _ if x.starts_with("--field=") || x.starts_with("--raw-field=") => fields.push(x),
            _ if x.starts_with('-') => {}
            _ if endpoint.is_none() => endpoint = Some(x),
            _ => {}
        }
        i += 1;
    }
    let Some(ep) = endpoint else {
        return deny("gh api without an endpoint");
    };
    if ep.trim_start_matches('/') == "graphql" {
        // GraphQL is POST on the wire but read-only here: queries only.
        if fields
            .iter()
            .any(|f| f.to_ascii_lowercase().contains("mutation"))
        {
            return deny("graphql mutation");
        }
        return Ok(());
    }
    if !fields.is_empty() {
        return deny("-f/-F fields imply POST");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &str) -> Vec<String> {
        s.split_whitespace().map(String::from).collect()
    }

    #[test]
    fn table() {
        let cases: &[(&str, bool)] = &[
            ("auth status", true),
            ("api user", true),
            ("api rate_limit", true),
            ("api user/teams", true),
            ("api -X GET user", true),
            ("api --method=get user", true),
            ("api graphql -f query=query{viewer{login}}", true),
            ("api graphql -F n=1 -f query=query{viewer{login}}", true),
            ("api -X POST repos/a/b/issues", false),
            ("api -XDELETE repos/a/b", false),
            ("api --method PATCH repos/a/b", false),
            ("api --method=PUT repos/a/b", false),
            ("api repos/a/b/issues -f title=x", false),
            ("api repos/a/b/issues -F title=x", false),
            ("api repos/a/b/issues -ftitle=x", false),
            ("api user --input body.json", false),
            ("api graphql -f query=mutation{x}", false),
            ("api graphql -f query=MUTATION{x}", false),
            ("api", false),
            ("pr merge 1", false),
            ("issue create", false),
            ("auth login", false),
            ("auth status; rm", false),
            ("", false),
        ];
        for (cmd, ok) in cases {
            assert_eq!(check(&v(cmd)).is_ok(), *ok, "{cmd}");
        }
    }
}
