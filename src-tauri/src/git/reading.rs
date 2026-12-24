//! U71: in what order to read a PR. What the change is about first, then its
//! tests and docs, and last what tools wrote. Judged by path and size alone.

use std::collections::HashMap;

use super::review::FileChange;

/// What a file is for, in the order to read them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    Core,
    Test,
    Docs,
    Generated,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Core => "core",
            Self::Test => "test",
            Self::Docs => "docs",
            Self::Generated => "generated",
        }
    }
}

const LOCKS: &[&str] = &[
    "cargo.lock",
    "package-lock.json",
    "npm-shrinkwrap.json",
    "pnpm-lock.yaml",
    "yarn.lock",
    "bun.lock",
    "bun.lockb",
    "deno.lock",
    "composer.lock",
    "gemfile.lock",
    "poetry.lock",
    "pdm.lock",
    "uv.lock",
    "pipfile.lock",
    "go.sum",
    "flake.lock",
    "mix.lock",
    "pubspec.lock",
    "podfile.lock",
    "packages.lock.json",
    ".terraform.lock.hcl",
    "gradle.lockfile",
];
const GENERATED_DIRS: &[&str] = &[
    "node_modules",
    "vendor",
    "third_party",
    "dist",
    "__generated__",
    "generated",
    "__snapshots__",
];
const GENERATED_ENDS: &[&str] = &[
    ".min.js",
    ".min.css",
    ".map",
    ".snap",
    ".pb.go",
    "_pb2.py",
    "_pb2_grpc.py",
    ".g.dart",
    ".freezed.dart",
    ".designer.cs",
];
const TEST_DIRS: &[&str] = &[
    "test",
    "tests",
    "__tests__",
    "spec",
    "specs",
    "e2e",
    "fixtures",
    "testdata",
    "cypress",
];
const DOC_ENDS: &[&str] = &[".md", ".mdx", ".rst", ".adoc", ".txt"];

pub fn kind(path: &str) -> Kind {
    let lower = path.to_lowercase();
    let mut dirs: Vec<&str> = lower.split('/').collect();
    let name = dirs.pop().unwrap_or("");
    let within = |list: &[&str]| dirs.iter().any(|d| list.contains(d));
    let ends = |list: &[&str]| list.iter().any(|e| name.ends_with(e));
    if LOCKS.contains(&name)
        || within(GENERATED_DIRS)
        || ends(GENERATED_ENDS)
        || name.contains(".generated.")
        || name.contains(".gen.")
    {
        return Kind::Generated;
    }
    // The name without its last ending: `a.test.ts` is `a.test`.
    let stem = name.rsplit_once('.').map_or(name, |(s, _)| s);
    let java = path
        .rsplit('/')
        .next()
        .and_then(|n| n.rsplit_once('.'))
        .is_some_and(|(s, _)| s.ends_with("Test") || s.ends_with("Tests") || s.ends_with("Spec"));
    if within(TEST_DIRS)
        || java
        || stem.starts_with("test_")
        || [".test", ".spec", "_test", "_tests", "_spec", "-test"]
            .iter()
            .any(|e| stem.ends_with(e))
    {
        return Kind::Test;
    }
    if DOC_ENDS.iter().any(|e| name.ends_with(e)) && name != "requirements.txt"
        || dirs.first() == Some(&"docs")
    {
        return Kind::Docs;
    }
    Kind::Core
}

/// Each file's place in the reading order. The folder with the most changed
/// lines comes first within a kind, and its largest change first within it.
pub fn ranks(files: &[FileChange]) -> Vec<u32> {
    let size = |f: &FileChange| u64::from(f.additions) + u64::from(f.deletions);
    let keyed: Vec<(Kind, &str)> = files
        .iter()
        .map(|f| (kind(&f.path), f.path.rsplit_once('/').map_or("", |p| p.0)))
        .collect();
    let mut total: HashMap<(Kind, &str), u64> = HashMap::new();
    for (f, k) in files.iter().zip(&keyed) {
        *total.entry(*k).or_default() += size(f);
    }
    let mut order: Vec<usize> = (0..files.len()).collect();
    order.sort_by(|&a, &b| {
        let ((ka, da), (kb, db)) = (keyed[a], keyed[b]);
        ka.cmp(&kb)
            .then_with(|| total[&(kb, db)].cmp(&total[&(ka, da)]))
            .then_with(|| da.cmp(db))
            .then_with(|| size(&files[b]).cmp(&size(&files[a])))
            .then_with(|| files[a].path.cmp(&files[b].path))
    });
    let mut out = vec![0; files.len()];
    for (place, i) in order.into_iter().enumerate() {
        out[i] = u32::try_from(place).unwrap_or(u32::MAX);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(path: &str, additions: u32) -> FileChange {
        FileChange {
            path: path.into(),
            old_path: None,
            status: "modified",
            old_blob: None,
            new_blob: None,
            additions,
            deletions: 0,
            binary: false,
            submodule: false,
        }
    }

    #[test]
    fn tells_what_a_file_is_for_by_its_path() {
        for (path, want) in [
            ("src/app.ts", Kind::Core),
            ("src/latest.ts", Kind::Core),
            ("src/contest/list.py", Kind::Core),
            ("requirements.txt", Kind::Core),
            ("src/genes.rs", Kind::Core),
            ("Dockerfile", Kind::Core),
            ("src/app.test.ts", Kind::Test),
            ("src/app_test.go", Kind::Test),
            ("app/UserTest.java", Kind::Test),
            ("test_app.py", Kind::Test),
            ("tests/data/in.json", Kind::Test),
            ("README.md", Kind::Docs),
            ("docs/usage.png", Kind::Docs),
            ("src-tauri/Cargo.lock", Kind::Generated),
            ("web/dist/app.js", Kind::Generated),
            ("a/__snapshots__/b.test.ts.snap", Kind::Generated),
            ("api/user.pb.go", Kind::Generated),
            ("src/api.generated.ts", Kind::Generated),
        ] {
            assert_eq!(kind(path), want, "{path}");
        }
    }

    #[test]
    fn the_core_comes_first_by_where_most_changed() {
        let files = [
            change("Cargo.lock", 900),
            change("README.md", 5),
            change("src/a/one.rs", 10),
            change("src/b/small.rs", 2),
            change("src/b/big.rs", 50),
            change("tests/b.rs", 400),
        ];
        let ranks = ranks(&files);
        let mut order: Vec<_> = files.iter().zip(ranks).collect();
        order.sort_by_key(|o| o.1);
        let paths: Vec<_> = order.iter().map(|o| o.0.path.as_str()).collect();
        assert_eq!(
            paths,
            [
                "src/b/big.rs",
                "src/b/small.rs",
                "src/a/one.rs",
                "tests/b.rs",
                "README.md",
                "Cargo.lock"
            ]
        );
    }
}
