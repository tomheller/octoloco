//! @mentions in comment text (I16). A handle is `@login` or `@org/team`,
//! compared without case. Text GitHub does not notify for is ignored: quoted
//! lines (`> ...`), fenced code and inline code, and an `@` glued to a word
//! (an email address).

/// The longest GitHub login.
const MAX_LOGIN: usize = 39;

fn word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// The text with quoted lines, fenced code and inline code removed.
fn visible(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut fenced = false;
    for line in text.lines() {
        let t = line.trim_start();
        if t.starts_with("```") || t.starts_with("~~~") {
            fenced = !fenced;
            continue;
        }
        if fenced || t.starts_with('>') {
            continue;
        }
        let mut code = false;
        for c in line.chars() {
            if c == '`' {
                code = !code;
            } else if !code {
                out.push(c);
            }
        }
        out.push('\n');
    }
    out
}

/// Every distinct handle mentioned, lower-cased, in order of appearance.
pub fn handles(text: &str) -> Vec<String> {
    let t = visible(text);
    let chars: Vec<char> = t.chars().collect();
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] != '@' || (i > 0 && (word(chars[i - 1]) || chars[i - 1] == '@')) {
            i += 1;
            continue;
        }
        let mut j = i + 1;
        // login: alphanumerics and single hyphens, not ending in a hyphen.
        while j < chars.len()
            && (chars[j].is_ascii_alphanumeric() || (chars[j] == '-' && j > i + 1))
        {
            j += 1;
        }
        let mut login: String = chars[i + 1..j].iter().collect();
        while login.ends_with('-') {
            login.pop();
            j -= 1;
        }
        if login.is_empty() || login.len() > MAX_LOGIN {
            i = j.max(i + 1);
            continue;
        }
        let mut handle = login;
        // `@org/team`: a slug of word characters, dots and hyphens.
        if j + 1 < chars.len() && chars[j] == '/' {
            let mut k = j + 1;
            while k < chars.len() && (word(chars[k]) || chars[k] == '-' || chars[k] == '.') {
                k += 1;
            }
            let slug: String = chars[j + 1..k].iter().collect();
            let slug = slug.trim_end_matches('.');
            if !slug.is_empty() {
                handle = format!("{handle}/{slug}");
                j += 1 + slug.chars().count();
            }
        }
        let handle = handle.to_ascii_lowercase();
        if !out.contains(&handle) {
            out.push(handle);
        }
        i = j.max(i + 1);
    }
    out
}

/// The handles joined by spaces for storage; `None` when there are none.
pub fn joined(text: &str) -> Option<String> {
    let h = handles(text);
    (!h.is_empty()).then(|| h.join(" "))
}

/// True when a stored `mentions` value names `login` or one of `teams`
/// (`org/slug`).
pub fn names_me(stored: &str, login: &str, teams: &[String]) -> bool {
    stored
        .split(' ')
        .any(|h| h.eq_ignore_ascii_case(login) || teams.iter().any(|t| h.eq_ignore_ascii_case(t)))
}
