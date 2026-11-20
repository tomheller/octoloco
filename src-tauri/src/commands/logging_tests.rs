//! #110 (N3): structured logs go to a file as one JSON line per event,
//! initialised from the startup path in `lib.rs`, and never contain a GitHub
//! token (any of the six prefixes, listed here as literals), a header,
//! JSON-field or secret-named value, or a process environment dump secret.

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

/// The six GitHub token prefixes, written here as literals (each split in
/// two so the pre-commit secret scanner sees no token-shaped text). The
/// redactor's own list is checked against this one, never used to build
/// test tokens.
const PREFIXES: [&str; 6] = [
    concat!("gh", "p_"),
    concat!("gh", "o_"),
    concat!("gh", "s_"),
    concat!("gh", "u_"),
    concat!("gh", "r_"),
    concat!("github", "_pat_"),
];

/// One fake token per literal prefix, assembled at run time.
fn tokens() -> Vec<String> {
    PREFIXES
        .iter()
        .enumerate()
        .map(|(n, p)| format!("{p}{}{n}", "Fake0Test1Value2Abc3Def4Ghi5Jkl6Mno7"))
        .collect()
}

/// A classic 40-hex token (no prefix), assembled at run time.
fn hex40() -> String {
    "0123456789abcdef".repeat(3)[..40].to_string()
}

/// Standard base64 (no dependency for one test).
fn b64(data: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for c in data.chunks(3) {
        let n = (u32::from(c[0]) << 16)
            | (u32::from(*c.get(1).unwrap_or(&0)) << 8)
            | u32::from(*c.get(2).unwrap_or(&0));
        for k in 0..4 {
            if k <= c.len() {
                out.push(A[(n >> (18 - 6 * k)) as usize & 63] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// Asserts no `secret`, nor its last 12 characters, is in `text`.
fn assert_gone(text: &str, secret: &str, what: &str) {
    assert!(!text.contains(secret), "{what} leaked");
    let tail = &secret[secret.len().saturating_sub(12)..];
    assert!(!text.contains(tail), "part of {what} leaked");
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

// --- clause 2: every token form, after a word character and in a URL; the prefix list is pinned ---

#[test]
fn n3_the_redactor_covers_exactly_the_six_literal_prefixes() {
    let mut mine = TOKEN_PREFIXES.to_vec();
    let mut want = PREFIXES.to_vec();
    mine.sort_unstable();
    want.sort_unstable();
    assert_eq!(
        mine, want,
        "TOKEN_PREFIXES must be exactly the six prefixes"
    );
    // Each prefix on its own, with no other cue, is redacted.
    for tok in tokens() {
        assert_eq!(redact(&format!("x {tok} y")), format!("x {REDACTED} y"));
    }
}

#[test]
fn n3_tokens_in_any_form_never_reach_the_file() {
    let t = temp_dir("tokens");
    let toks = tokens();
    let text = logged(&t.0, || {
        for tok in &toks {
            tracing::info!("gh said {tok}");
            tracing::info!("gh said: Authorization: token {tok}");
            tracing::info!(token = tok, header = %format!("Bearer {tok}"), "field");
            tracing::error!(err = ?format!("bad credentials for {tok}"), "debug field");
            tracing::info!("after a word: token_{tok} and x{tok}");
            tracing::info!("url: https://x-access-token:{tok}@github.com/acme/w.git");
            tracing::info!(url = %format!("https://api.github.com/user?access_token={tok}&a=1"));
        }
        tracing::info!(tokens = ?toks, "all at once");
    });
    for (tok, p) in toks.iter().zip(PREFIXES) {
        assert_gone(&text, tok, p);
    }
    assert!(text.contains(REDACTED));
    assert_eq!(json_lines(&text).len(), toks.len() * 7 + 1);
}

// --- clause 3: header values, JSON token fields and secret-named assignments in any case ---

#[test]
fn n3_authorization_bearer_and_basic_header_values_never_reach_the_file() {
    let t = temp_dir("headers");
    let hex = hex40();
    let installation = format!("{}{}", PREFIXES[2], "InstallationTok3n0123456789abcdefXYZ");
    let basic = b64(format!("x-access-token:{installation}").as_bytes());
    let text = logged(&t.0, || {
        tracing::info!("Authorization: Bearer {hex}");
        tracing::info!("authorization: token {hex}");
        tracing::info!("AUTHORIZATION: Basic {basic}");
        tracing::info!(header = %format!("Bearer {hex}"), "bearer field");
        tracing::info!(header = %format!("Basic {basic}"), "basic field");
        tracing::info!(
            headers = ?vec![("Authorization", format!("Bearer {hex}"))],
            "headers as a list"
        );
    });
    assert_gone(&text, &hex, "the bearer/token value");
    assert_gone(&text, &basic, "the basic credential");
    assert_gone(&text, &installation, "the installation token");
    assert_eq!(json_lines(&text).len(), 6);
}

#[test]
fn n3_json_access_token_and_token_fields_never_reach_the_file() {
    let t = temp_dir("json");
    let hex = hex40();
    let other = hex.chars().rev().collect::<String>();
    let body = serde_json::json!({
        "access_token": hex,
        "token": other,
        "token_type": "bearer",
        "scope": "repo"
    })
    .to_string();
    let text = logged(&t.0, || {
        tracing::info!("oauth reply: {body}");
        tracing::info!(reply = %body, "as a field");
        tracing::info!(access_token = %hex, token = %other, "as fields");
    });
    assert_gone(&text, &hex, "access_token");
    assert_gone(&text, &other, "token");
    // The rest of the reply is still there.
    assert!(text.contains("repo"));
    assert_eq!(json_lines(&text).len(), 3);
}

#[test]
fn n3_secret_named_assignments_in_either_case_never_reach_the_file() {
    let t = temp_dir("names");
    let values: Vec<String> = (0..6).map(|n| format!("val{n}-Abc123Def456Xyz")).collect();
    let text = logged(&t.0, || {
        tracing::info!("gh_token={}", values[0]);
        tracing::info!("github_token={} next=1", values[1]);
        tracing::info!("GH_TOKEN={}", values[2]);
        tracing::info!("Gh_Token: {}", values[3]);
        tracing::info!("export GITHUB_TOKEN=\"{}\"", values[4]);
        tracing::info!(cfg = %format!("client_secret = {}", values[5]), "spaced");
    });
    for (n, v) in values.iter().enumerate() {
        assert_gone(&text, v, &format!("assignment {n}"));
    }
    assert_eq!(json_lines(&text).len(), 6);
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
    let line = r#"{"fields":{"message":"synced acme/widgets #7","author_login":"alice","ghp":"x","key":"y","head_sha":"0123abcd"}}"#;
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
        redact(&format!(
            r"a=1\nGH_TOKEN=abc123xyz\n{}abcdef123",
            PREFIXES[0]
        )),
        format!(r"a=1\nGH_TOKEN={REDACTED}\n{REDACTED}")
    );
    assert_eq!(
        redact(&format!("token {}abcdef123 end", PREFIXES[0])),
        format!("token {REDACTED} end")
    );
    // `token = v` is redacted by name, not left half done.
    assert_eq!(redact("token = abc123"), format!("token = {REDACTED}"));
}
