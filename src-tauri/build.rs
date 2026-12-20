fn main() {
    tauri_build::build();

    // Tauri's dependencies import a function that only exists in version 6 of
    // the Windows common-controls library, and a binary opts in to it with a
    // manifest. Tauri embeds one in the app but not in the test programs, so
    // on Windows they would not even start (STATUS_ENTRYPOINT_NOT_FOUND).
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc")
    {
        let manifest =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("windows-test.manifest");
        println!("cargo:rerun-if-changed={}", manifest.display());
        println!("cargo:rustc-link-arg-tests=/MANIFEST:EMBED");
        println!(
            "cargo:rustc-link-arg-tests=/MANIFESTINPUT:{}",
            manifest.display()
        );
        println!("cargo:rustc-link-arg-tests=/MANIFESTUAC:NO");
    }
}
