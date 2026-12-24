//! U75: a suggested change from a review comment, put into a file. Pure text
//! work: the lines are found by what they say, not by their number alone, so
//! a worktree that moved on is changed in the right place or not at all.

/// The lines of the one suggestion in a comment. `None` when there is none,
/// more than one, or one that never ends.
pub fn only_suggestion(body: &str) -> Option<Vec<String>> {
    let mut found: Option<Vec<String>> = None;
    // The open fence, and the lines so far when it is a suggestion.
    let mut open: Option<(char, usize, Option<Vec<String>>)> = None;
    for line in body.lines() {
        let fence = fence(line);
        match open.take() {
            None => {
                if let Some((c, n, info)) = fence
                    && !(c == '`' && info.contains('`'))
                {
                    let lines = info.eq_ignore_ascii_case("suggestion").then(Vec::new);
                    open = Some((c, n, lines));
                }
            }
            Some((c, n, code)) => {
                let ends = fence.is_some_and(|(d, m, info)| d == c && m >= n && info.is_empty());
                match (ends, code) {
                    (true, Some(code)) => {
                        if found.replace(code).is_some() {
                            return None;
                        }
                    }
                    (true, None) => {}
                    (false, Some(mut code)) => {
                        code.push(line.to_string());
                        open = Some((c, n, Some(code)));
                    }
                    (false, None) => open = Some((c, n, None)),
                }
            }
        }
    }
    if matches!(open, Some((_, _, Some(_)))) {
        return None;
    }
    found
}

/// A code fence line: its character, its length and what follows.
fn fence(line: &str) -> Option<(char, usize, &str)> {
    let t = line.trim_start_matches(' ');
    if line.len() - t.len() > 3 {
        return None;
    }
    let c = t.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let n = t.chars().take_while(|d| *d == c).count();
    (n >= 3).then(|| (c, n, t[n..].trim()))
}

fn bare(line: &str) -> &str {
    let line = line.strip_suffix('\n').unwrap_or(line);
    line.strip_suffix('\r').unwrap_or(line)
}

/// Lines `start..=end` (from 1) of a text, without their line ends.
pub fn lines_of(text: &str, start: u32, end: u32) -> Option<Vec<String>> {
    let (start, end) = (start as usize, end as usize);
    if start == 0 || end < start {
        return None;
    }
    let got: Vec<String> = text
        .split_inclusive('\n')
        .skip(start - 1)
        .take(end - start + 1)
        .map(|l| bare(l).to_string())
        .collect();
    (got.len() == end - start + 1).then_some(got)
}

/// `text` with `old` replaced by `new`, and the line (from 1) where that
/// starts. `old` is looked for at line `at` first; elsewhere it must be there
/// exactly once. `None` when it is not.
pub fn replace(text: &str, at: u32, old: &[String], new: &[String]) -> Option<(String, u32)> {
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    if old.is_empty() || lines.len() < old.len() {
        return None;
    }
    let here = |i: usize| {
        lines
            .get(i..i + old.len())
            .is_some_and(|l| l.iter().zip(old).all(|(a, b)| bare(a) == b))
    };
    let start = (at as usize)
        .checked_sub(1)
        .filter(|i| here(*i))
        .or_else(|| {
            let mut all = (0..=lines.len() - old.len()).filter(|i| here(*i));
            all.next().filter(|_| all.next().is_none())
        })?;
    let end = start + old.len();
    // The file's own line ends, and none after a last line that had none.
    let crlf = lines[start..end]
        .iter()
        .chain(&lines)
        .find(|l| l.ends_with('\n'))
        .is_some_and(|l| l.ends_with("\r\n"));
    let brk = if crlf { "\r\n" } else { "\n" };
    let mut out: String = lines[..start].concat();
    out.push_str(&new.join(brk));
    if !new.is_empty() && lines[end - 1].ends_with('\n') {
        out.push_str(brk);
    }
    out.push_str(&lines[end..].concat());
    Some((out, u32::try_from(start + 1).ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(l: &[&str]) -> Vec<String> {
        l.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn reads_the_one_suggestion_as_github_does() {
        for (body, want) in [
            (
                "Try:\n```suggestion\r\na\r\n  b\r\n```\r\nok?",
                Some(v(&["a", "  b"])),
            ),
            (
                "````suggestion\n```js\nx\n```\n````",
                Some(v(&["```js", "x", "```"])),
            ),
            ("```suggestion\n```", Some(vec![])),
            ("~~~ Suggestion\na\n~~~", Some(v(&["a"]))),
            ("```md\n```suggestion\na\n```", None),
            ("```suggestion\na\n```\n```suggestion\nb\n```", None),
            ("```suggestion\nnever ends", None),
            ("    ```suggestion\na\n```", None),
            ("just words", None),
        ] {
            assert_eq!(only_suggestion(body), want, "{body:?}");
        }
    }

    #[test]
    fn replaces_the_lines_where_they_are_now() {
        let (one, two) = (v(&["b"]), v(&["B", "BB"]));
        let r = |text: &str, at| replace(text, at, &one, &two);
        assert_eq!(r("a\nb\nc\n", 2), Some(("a\nB\nBB\nc\n".into(), 2)));
        // Two lines were added above it.
        assert_eq!(r("x\ny\na\nb\n", 2), Some(("x\ny\na\nB\nBB\n".into(), 4)));
        // Twice, but once where it should be.
        assert_eq!(r("b\nb\n", 2), Some(("b\nB\nBB\n".into(), 2)));
        assert_eq!(r("b\nb\nc\n", 3), None);
        assert_eq!(r("a\nc\n", 2), None);
        assert_eq!(r("", 1), None);
    }

    #[test]
    fn keeps_the_line_ends_of_the_file() {
        let (one, two) = (v(&["b"]), v(&["B", "BB"]));
        assert_eq!(
            replace("a\r\nb\r\n", 2, &one, &two),
            Some(("a\r\nB\r\nBB\r\n".into(), 2))
        );
        assert_eq!(
            replace("a\r\nb", 2, &one, &two),
            Some(("a\r\nB\r\nBB".into(), 2))
        );
        assert_eq!(replace("a\nb\nc", 2, &one, &[]), Some(("a\nc".into(), 2)));
    }

    #[test]
    fn takes_only_lines_that_are_there() {
        assert_eq!(lines_of("a\r\nb\nc", 2, 3), Some(v(&["b", "c"])));
        for (a, b) in [(0, 1), (3, 4), (2, 1)] {
            assert_eq!(lines_of("a\nb\nc", a, b), None);
        }
    }
}
