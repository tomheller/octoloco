//! #110 (N3): structured logs go to a file as one JSON line per event and
//! never contain GitHub tokens or a process environment dump's secrets; the
//! startup path in `lib.rs` initialises it.

use super::*;
use std::path::PathBuf;

struct TempDir(PathBuf);

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn temp_dir(tag: &str) -> TempDir {
    let dir = std::env::temp_dir().join(format!("octoloco-a110-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    TempDir(dir)
}

/// Runs `f` with the file subscriber for `dir` as this thread's default and
/// returns the log file's text.
fn logged(dir: &Path, f: impl FnOnce()) -> String {
    let (path, sub) = subscriber(dir).unwrap();
    tracing::subscriber::with_default(sub, f);
    std::fs::read_to_string(path).unwrap()
}

/// Every line is one JSON object.
fn json_lines(text: &str) -> Vec<serde_json::Value> {
    text.lines()
        .map(|l| serde_json::from_str(l).unwrap_or_else(|e| panic!("not JSON ({e}): {l}")))
        .collect()
}

/// Fake tokens of every GitHub form, assembled at run time from the prefix
/// list so no token-shaped literal sits in the source.
fn tokens() -> Vec<String> {
    TOKEN_PREFIXES
        .iter()
        .enumerate()
        .map(|(n, p)| format!("{p}{}{n}", "Fake0Test1Value2Abc3Def4Ghi5Jkl6Mno7"))
        .collect()
}

#[test]
fn n3_startup_path_initialises_logging_and_the_file_appears() {
    let t = temp_dir("startup");
    assert!(!t.0.join(LOG_FILE).exists());
    // The very function `run`'s setup calls with the app log directory.
    let path = crate::init_logging(&t.0).unwrap();
    assert_eq!(path, t.0.join(LOG_FILE));
    assert!(path.is_file(), "log file created at startup");
    let toks = tokens();
    tracing::info!(token = toks[0].as_str(), "startup check {}", toks[3]);
    let text = std::fs::read_to_string(&path).unwrap();
    let lines = json_lines(&text);
    assert!(
        lines
            .iter()
            .any(|l| l["fields"]["event"] == "logging_started"),
        "startup line missing: {text}"
    );
    assert!(text.contains("startup check"), "{text}");
    assert!(
        !text.contains(&toks[0]) && !text.contains(&toks[3]),
        "{text}"
    );
    // The setup closure in lib.rs calls it with the app log directory first.
    let lib = include_str!("../lib.rs");
    let setup = &lib[lib.find(".setup(move |app| {").expect("setup closure")..];
    let setup = &setup[..setup.find("})").unwrap()];
    assert!(
        setup.contains("init_logging(&app.path().app_log_dir()?)?;"),
        "run's setup must call init_logging with the app log dir"
    );
}

#[test]
fn n3_each_event_is_one_json_line_appended() {
    let t = temp_dir("lines");
    let text = logged(&t.0, || {
        tracing::info!(pr = 7, "first");
        tracing::warn!(repo = "acme/widgets", "second");
    });
    let lines = json_lines(&text);
    assert_eq!(lines.len(), 2, "{text}");
    assert_eq!(lines[0]["fields"]["message"], "first");
    assert_eq!(lines[0]["fields"]["pr"], 7);
    assert_eq!(lines[1]["level"], "WARN");
    assert_eq!(lines[1]["fields"]["repo"], "acme/widgets");
    // Appends: a second subscriber on the same dir keeps the first lines.
    let again = logged(&t.0, || tracing::info!("third"));
    assert_eq!(json_lines(&again).len(), 3);
}

#[test]
fn n3_tokens_in_messages_or_fields_never_reach_the_file() {
    let t = temp_dir("tokens");
    let toks = tokens();
    let text = logged(&t.0, || {
        for tok in &toks {
            tracing::info!("gh said: Authorization: token {tok}");
            tracing::info!(token = tok, header = %format!("Bearer {tok}"), "field");
            tracing::error!(err = ?format!("bad credentials for {tok}"), "debug field");
        }
        tracing::info!(tokens = ?toks, "all at once");
    });
    for tok in &toks {
        assert!(!text.contains(tok), "{tok} leaked: {text}");
        let tail = &tok[tok.len() - 12..];
        assert!(!text.contains(tail), "part of {tok} leaked");
    }
    assert!(text.contains(REDACTED));
    assert_eq!(json_lines(&text).len(), toks.len() * 3 + 1);
}

#[test]
fn n3_an_environment_dump_leaves_no_secret_value() {
    let t = temp_dir("env");
    let secrets = [
        ("GH_TOKEN", "s3cr3t-gh-token-value"),
        ("GITHUB_TOKEN", "plain-github-token-value"),
        ("GH_ENTERPRISE_TOKEN", "enterprise-token-value"),
        ("NPM_AUTH_TOKEN", "npm-auth-value-123"),
        ("AWS_SECRET_ACCESS_KEY", "wJalrXUtnFEMI/K7MDENG"),
    ];
    let mut env: Vec<(String, String)> = std::env::vars().collect();
    env.extend(secrets.iter().map(|(k, v)| ((*k).into(), (*v).into())));
    let shell: String = env.iter().map(|(k, v)| format!("{k}={v}\n")).collect();
    let text = logged(&t.0, || {
        tracing::info!("gh env: {:?}", env);
        tracing::info!(env = ?env, "env as a field");
        tracing::info!("env output:\n{shell}");
        let map: std::collections::BTreeMap<_, _> = env.iter().cloned().collect();
        tracing::info!(env = %serde_json::to_string(&map).unwrap(), "env as json");
    });
    for (k, v) in secrets {
        assert!(!text.contains(v), "{k}'s value leaked");
    }
    // Every secret-looking variable really set in this process stays out too.
    for s in env_secrets() {
        assert!(!text.contains(&s), "a process secret leaked");
    }
    assert_eq!(json_lines(&text).len(), 4);
}

#[test]
fn n3_redaction_leaves_ordinary_text_alone() {
    let line = r#"{"fields":{"message":"synced acme/widgets #7","author_login":"alice","ghp":"x","key":"y"}}"#;
    assert_eq!(redact(line), line);
    assert_eq!(redact("gh_pages ghp_ alone"), "gh_pages ghp_ alone");
    assert_eq!(
        redact("GH_TOKEN=abc123xyz rest"),
        format!("GH_TOKEN={REDACTED} rest")
    );
    // An empty value never swallows the escape that follows it.
    assert_eq!(redact(r"GH_TOKEN=\nNEXT=1"), r"GH_TOKEN=\nNEXT=1");
    // JSON-escaped newlines still start a new name or token.
    assert_eq!(
        redact(r"a=1\nGH_TOKEN=abc123xyz\nghp_abcdef123"),
        format!(r"a=1\nGH_TOKEN={REDACTED}\n{REDACTED}")
    );
    assert_eq!(
        redact("token ghp_abcdef123 end"),
        format!("token {REDACTED} end")
    );
}
