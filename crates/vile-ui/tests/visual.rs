//! Review screenshots of the gallery. Not pixel asserts. Run with
//! `cargo test -p vile-ui --test visual -- --ignored`.
//! PNGs go to `target/visual/vile-ui/<section>-<theme>.png` in the workspace root.
//!
//! `VisualTestAppContext` creates the macOS platform, which must happen on the main thread.
//! libtest runs every test on a spawned thread, and a `harness = false` target would need a
//! Cargo.toml change. So this test runs `gallery --screenshots <dir>`, where the rendering code
//! (`examples/gallery_view/mod.rs`, `write_screenshots`) runs on the process main thread.
#![cfg(target_os = "macos")]

use std::path::PathBuf;
use std::process::Command;

#[test]
#[ignore = "needs a macOS GPU session; writes review PNGs"]
fn render_gallery_sections() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let dir = root.join("target/visual/vile-ui");
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let status = Command::new(cargo)
        .args(["run", "-q", "-p", "vile-ui", "--example", "gallery", "--"])
        .arg("--screenshots")
        .arg(&dir)
        .current_dir(&root)
        .status()
        .expect("start gallery");
    assert!(status.success(), "gallery --screenshots failed: {status}");
    for name in [
        "buttons-light.png",
        "overlays-dark.png",
        "overlay-palette-dark.png",
    ] {
        let path = dir.join(name);
        let len = std::fs::metadata(&path)
            .unwrap_or_else(|e| panic!("{}: {e}", path.display()))
            .len();
        assert!(len > 0, "{} is empty", path.display());
    }
}
