//! U74: looking beyond the diff. Text search and whole files at a PR's head,
//! read from the clone's objects, so nothing has to be checked out.

use std::path::Path;

use super::cmd::{GitError, git, git_capped};

/// Lines given back at most.
pub const MOST_HITS: usize = 500;
const MOST_FILES: usize = 50;
/// A minified line would fill the window.
const LONGEST: usize = 240;
/// Output read at most; a common word in a large repo has much more.
const MOST_BYTES: u64 = 8 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    pub path: String,
    /// Counted from 1.
    pub line: u32,
    pub text: String,
    /// The line looks like where the name is defined.
    pub defines: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Found {
    /// Definitions first, then as git lists them.
    pub hits: Vec<Hit>,
    /// Files whose path has the text.
    pub files: Vec<String>,
    /// There is more than what is here.
    pub more: bool,
}

/// Whether `line` seems to define `name`: the name right after a word that
/// introduces one, in the common languages.
fn defines(line: &str, name: &str) -> bool {
    const WORDS: &[&str] = &[
        "fn",
        "func",
        "fun",
        "function",
        "def",
        "class",
        "struct",
        "enum",
        "trait",
        "interface",
        "type",
        "const",
        "static",
        "let",
        "var",
        "val",
        "module",
        "mod",
        "record",
        "object",
        "macro_rules!",
    ];
    let word = |c: char| c.is_alphanumeric() || c == '_' || c == '$';
    line.match_indices(name).any(|(i, _)| {
        let after = line[i + name.len()..].chars().next();
        let before = line[..i].trim_end_matches('*');
        !after.is_some_and(word)
            && before.ends_with(char::is_whitespace)
            && before
                .split_whitespace()
                .next_back()
                .is_some_and(|w| WORDS.contains(&w))
    })
}

/// Where `text` is at commit `head`. Whole words only when `word`; without
/// it, capitals matter only when `text` has some.
pub fn find(clone: &Path, head: &str, text: &str, word: bool) -> Result<Found, GitError> {
    let mut args = vec![
        "grep",
        "-n",
        "-I",
        "-F",
        "-z",
        "--full-name",
        "--no-color",
        "--no-recurse-submodules",
        "--no-column",
        "--no-heading",
        "--no-break",
    ];
    let loose = !word && !text.chars().any(char::is_uppercase);
    if word {
        args.push("-w");
    } else if loose {
        args.push("-i");
    }
    args.extend(["-e", text, head, "--"]);
    let (out, cut) = git_capped(clone, &args, MOST_BYTES)?;
    let mut hits = Vec::new();
    let mut more = cut;
    // `<head>:<path> NUL <line> NUL <text> LF`; a path may hold a newline.
    let mut rest = out.as_slice();
    while let Some(at) = rest.iter().position(|b| *b == 0) {
        let (path, tail) = (&rest[..at], &rest[at + 1..]);
        let Some(mid) = tail.iter().position(|b| *b == 0) else {
            break;
        };
        let (line, tail) = (&tail[..mid], &tail[mid + 1..]);
        let Some(end) = tail.iter().position(|b| *b == b'\n') else {
            break;
        };
        rest = &tail[end + 1..];
        let path = String::from_utf8_lossy(path);
        let (Some(path), Ok(line)) = (
            path.strip_prefix(head).and_then(|p| p.strip_prefix(':')),
            String::from_utf8_lossy(line).parse(),
        ) else {
            continue;
        };
        let text_line = String::from_utf8_lossy(&tail[..end]);
        let shown = text_line.trim();
        hits.push(Hit {
            path: path.to_string(),
            line,
            defines: defines(shown, text),
            text: shown.chars().take(LONGEST).collect(),
        });
    }
    hits.sort_by_key(|h| !h.defines);
    more |= hits.len() > MOST_HITS;
    hits.truncate(MOST_HITS);

    let names = git(
        clone,
        &["ls-tree", "-r", "-z", "--name-only", "--full-tree", head],
    )?;
    let needle = text.to_lowercase();
    let mut files: Vec<String> = names
        .split('\0')
        .filter(|p| !p.is_empty())
        .filter(|p| {
            if loose {
                p.to_lowercase().contains(&needle)
            } else {
                p.contains(text)
            }
        })
        .map(str::to_string)
        .collect();
    more |= files.len() > MOST_FILES;
    files.truncate(MOST_FILES);
    Ok(Found { hits, files, more })
}

/// The blob of `path` at commit `head`; `None` when there is no such file.
pub fn blob_at(clone: &Path, head: &str, path: &str) -> Result<Option<String>, GitError> {
    let out = git(
        clone,
        &[
            "--literal-pathspecs",
            "ls-tree",
            "-z",
            "--full-tree",
            head,
            "--",
            path,
        ],
    )?;
    // `<mode> blob <sha> TAB <path> NUL`
    Ok(out.split('\0').find_map(|l| {
        let (meta, name) = l.split_once('\t')?;
        let mut m = meta.split(' ').skip(1);
        (name == path && m.next() == Some("blob"))
            .then(|| m.next().map(str::to_string))
            .flatten()
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::test_repo::{Fixture, sh_git};

    fn repo(tag: &str, files: &[(&str, &str)]) -> (Fixture, String) {
        let f = Fixture::new(tag);
        for (path, text) in files {
            let p = f.clone.join(path);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        }
        sh_git(&f.clone, &["add", "-A"]);
        sh_git(&f.clone, &["commit", "-q", "-m", "x"]);
        let head = sh_git(&f.clone, &["rev-parse", "HEAD"]);
        (f, head)
    }

    #[test]
    fn finds_a_name_where_it_is_defined_first() {
        let (f, head) = repo(
            "fd-name",
            &[
                ("a/use.ts", "x();\nconst y = rate(1); // rate\n"),
                (
                    "b/rate.ts",
                    "\texport function rate(n) {}\nrates();\nRate();\n",
                ),
                ("bin.dat", "rate\0"),
            ],
        );
        // Another version is checked out: only the head asked for counts.
        std::fs::write(f.clone.join("a/use.ts"), "rate rate\n").unwrap();
        // The user's own settings change nothing.
        for (k, v) in [
            ("grep.lineNumber", "false"),
            ("grep.column", "true"),
            ("color.grep", "always"),
            ("grep.patternType", "perl"),
        ] {
            sh_git(&f.clone, &["config", k, v]);
        }
        let got = find(&f.clone, &head, "rate", true).unwrap();
        let hits: Vec<_> = got
            .hits
            .iter()
            .map(|h| (h.path.as_str(), h.line, h.defines))
            .collect();
        assert_eq!(hits, [("b/rate.ts", 1, true), ("a/use.ts", 2, false)]);
        assert_eq!(got.hits[0].text, "export function rate(n) {}");
        assert_eq!(got.files, ["b/rate.ts"]);
        assert!(!got.more);
        // As text it is also in `rates` and, in small letters, in `Rate`.
        let got = find(&f.clone, &head, "rate", false).unwrap();
        assert_eq!(got.hits.len(), 4);
        assert_eq!(find(&f.clone, &head, "Rate", false).unwrap().hits.len(), 1);
    }

    #[test]
    fn what_is_not_there_is_no_error_and_odd_text_is_only_text() {
        let (f, head) = repo("fd-none", &[("a.txt", "--open-files=x [a-z]*\n")]);
        assert_eq!(
            find(&f.clone, &head, "nowhere-at-all", true).unwrap(),
            Found::default()
        );
        for text in ["--open-files=x", "[a-z]*"] {
            assert_eq!(find(&f.clone, &head, text, false).unwrap().hits.len(), 1);
        }
        assert!(find(&f.clone, &"0".repeat(40), "a", false).is_err());
    }

    #[test]
    fn a_long_list_is_cut_and_says_so() {
        let many = "word\n".repeat(MOST_HITS + 5);
        let (f, head) = repo("fd-many", &[("a.txt", &many)]);
        let got = find(&f.clone, &head, "word", true).unwrap();
        assert_eq!((got.hits.len(), got.more), (MOST_HITS, true));
    }

    #[test]
    fn a_file_is_named_exactly() {
        let (f, head) = repo("fd-blob", &[("a/[x].txt", "hi\n"), ("a/x.txt", "no\n")]);
        let sha = blob_at(&f.clone, &head, "a/[x].txt").unwrap().unwrap();
        assert_eq!(sh_git(&f.clone, &["cat-file", "blob", &sha]), "hi");
        for none in ["a", "a/", "b.txt", "../a/x.txt"] {
            assert_eq!(blob_at(&f.clone, &head, none).unwrap_or(None), None);
        }
    }
}
