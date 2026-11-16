//! gh integration: read-only by construction (see `allowlist`).

pub mod allowlist;
pub mod check;
pub mod client;
pub mod error;
#[cfg(test)]
mod rate_limit_tests;
pub mod runner;

#[cfg(test)]
mod no_process_env_tests {
    /// Tests here must inject the environment on the Command, never mutate
    /// the process environment, which parallel tests can see. This scans the
    /// non-comment text of every source file under src/gh. The needles are
    /// assembled from pieces so this file does not match itself.
    #[test]
    fn no_process_wide_env_mutation() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/src/gh");
        let needles = [format!("set{}(", "_var"), format!("remove{}(", "_var")];
        let mut scanned = 0;
        for entry in std::fs::read_dir(dir).expect("read src/gh") {
            let path = entry.expect("entry").path();
            if path.extension().is_none_or(|e| e != "rs") {
                continue;
            }
            scanned += 1;
            let text = std::fs::read_to_string(&path).expect("read source");
            for (n, line) in text.lines().enumerate() {
                if line.trim_start().starts_with("//") {
                    continue;
                }
                for needle in &needles {
                    assert!(
                        !line.contains(needle.as_str()),
                        "{}:{}",
                        path.display(),
                        n + 1
                    );
                }
            }
        }
        assert!(scanned >= 7, "expected the gh sources, saw {scanned}");
    }
}
