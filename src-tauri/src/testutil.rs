//! Test helpers shared across modules: a fake `gh` that works on every
//! platform. The stand-in is the `fake_gh` example program (see
//! `examples/fake_gh.rs` for the files that steer it), copied to `<dir>/gh`.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

fn built_stub() -> &'static PathBuf {
    static STUB: OnceLock<PathBuf> = OnceLock::new();
    STUB.get_or_init(|| {
        // Ask cargo where the example lives: it is built already under
        // `cargo test`, and built here under `cargo test --lib`. (The test
        // binary's own path says nothing reliable about the target layout.)
        let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
        let mut cmd = std::process::Command::new(cargo);
        cmd.args(["build", "--example", "fake_gh", "--message-format=json"])
            .current_dir(env!("CARGO_MANIFEST_DIR"));
        if !cfg!(debug_assertions) {
            cmd.arg("--release");
        }
        let out = cmd
            .output()
            .expect("run cargo to build the fake_gh example");
        assert!(out.status.success(), "could not build the fake_gh example");
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
            .filter(|v| v["reason"] == "compiler-artifact" && v["target"]["name"] == "fake_gh")
            .filter_map(|v| v["executable"].as_str().map(PathBuf::from))
            .next_back()
            .expect("cargo did not report the fake_gh executable")
    })
}

/// Puts the stand-in at `<dir>/gh` (`gh.exe` on Windows), creating `dir`.
/// On Unix it is a symlink: a freshly copied executable that another test
/// thread's fork still holds open for writing cannot be started ("text file
/// busy"), and a link has no such window. A marker file lets the program find
/// `dir` when started through the link.
pub fn install_fake_gh(dir: &Path) -> PathBuf {
    std::fs::create_dir_all(dir).expect("create fake gh dir");
    std::fs::write(dir.join("fake-gh"), "").expect("write marker");
    let gh = dir.join(format!("gh{}", std::env::consts::EXE_SUFFIX));
    #[cfg(unix)]
    std::os::unix::fs::symlink(built_stub(), &gh).expect("link fake gh");
    #[cfg(not(unix))]
    std::fs::copy(built_stub(), &gh).expect("copy fake gh");
    gh
}

/// A PATH that finds the fake in `dir` first, then the system's basics.
pub fn path_with(dir: &Path) -> OsString {
    let mut parts = vec![dir.to_path_buf()];
    if cfg!(unix) {
        parts.push("/usr/bin".into());
        parts.push("/bin".into());
    }
    std::env::join_paths(parts).expect("join PATH")
}
