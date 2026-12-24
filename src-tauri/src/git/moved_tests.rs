use super::*;
use crate::git::review::changed_files;
use crate::git::test_repo::{Fixture, sh_git};

const BLOCK: &str = "fn price(rate: u32) -> u32 {\n    let sum = rate * 2;\n    sum + 1\n}\n";

/// The blocks moved between two versions of a set of files, as
/// `from:line > to:line xcount`, with `~` for re-indented and `=` for in place.
fn moves(tag: &str, before: &[(&str, &str)], after: &[(&str, &str)]) -> Vec<String> {
    let f = Fixture::new(tag);
    let mut trees = Vec::new();
    for set in [before, after] {
        for (path, _) in before.iter().chain(after) {
            let _ = std::fs::remove_file(f.clone.join(path));
        }
        for (path, text) in set {
            std::fs::write(f.clone.join(path), text).unwrap();
        }
        sh_git(&f.clone, &["add", "-A"]);
        trees.push(sh_git(&f.clone, &["write-tree"]));
    }
    let files = changed_files(&f.clone, &trees[0], &trees[1]).unwrap();
    moved(&f.clone, &trees[0], &trees[1], &files)
        .unwrap()
        .iter()
        .map(|m| {
            format!(
                "{}:{} > {}:{} x{}{}{}",
                files[m.from_file].path,
                m.from_line,
                files[m.to_file].path,
                m.to_line,
                m.count,
                if m.reindented { "~" } else { "" },
                if m.in_place { "=" } else { "" }
            )
        })
        .collect()
}

#[test]
fn a_block_moved_to_another_file_is_found_with_what_stayed_around_it() {
    let rest = "// one\n// two\n// three\n// four\n// five\n";
    let old = format!("{rest}{BLOCK}");
    let new = format!("mod tests;\n\n{BLOCK}// new words\n");
    let got = moves(
        "mv-file",
        &[("a.rs", &old), ("b.rs", "mod tests;\n")],
        &[("a.rs", rest), ("b.rs", &new)],
    );
    assert_eq!(got, ["a.rs:6 > b.rs:3 x4"]);
}

#[test]
fn indenting_anew_is_told_apart() {
    let inner: String = BLOCK.lines().map(|l| format!("    {l}\n")).collect();
    let got = moves(
        "mv-indent",
        &[("a.rs", BLOCK)],
        &[("a.rs", &format!("mod x {{\n{inner}}}\n"))],
    );
    // git takes the last `}` for the one that was there.
    assert_eq!(got, ["a.rs:1 > a.rs:2 x3~="]);
}

#[test]
fn short_or_empty_blocks_and_changed_ones_are_not_marked() {
    let got = moves(
        "mv-short",
        &[
            ("a.rs", "}\n}\n}\n}\nlet a = 1;\nlet b = 2;\n"),
            ("b.rs", BLOCK),
        ],
        &[
            ("c.rs", "}\n}\n}\n}\n"),
            ("d.rs", "let a = 1;\nlet b = 2;\n"),
            ("e.rs", &BLOCK.replace("* 2", "* 3")),
        ],
    );
    assert_eq!(got, [""; 0]);
}

#[test]
fn one_removed_block_explains_one_added_block() {
    let got = moves(
        "mv-twice",
        &[("a.rs", BLOCK), ("b.rs", "x\n"), ("c.rs", "y\n")],
        &[
            ("b.rs", &format!("x\n{BLOCK}")),
            ("c.rs", &format!("y\n{BLOCK}")),
        ],
    );
    assert_eq!(got, ["a.rs:1 > b.rs:2 x4"]);
}
