//! Review screenshots of the shell. Not pixel asserts. Run with
//! `cargo test -p vile-desktop --test visual -- --ignored`.
//! PNGs go to `target/visual/vile-desktop/` in the workspace root.
//!
//! `VisualTestAppContext` needs the process main thread on macOS and libtest runs tests on
//! spawned threads, so this runs `vile-app --screenshots <dir>` (feature `screenshots`).
#![cfg(target_os = "macos")]

use std::path::PathBuf;
use std::process::Command;

#[test]
#[ignore = "needs a macOS GPU session; writes review PNGs"]
fn render_shell_screenshots() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let dir = root.join("target/visual/vile-desktop");
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let status = Command::new(cargo)
        .args([
            "run",
            "-q",
            "-p",
            "vile-desktop",
            "--features",
            "screenshots",
            "--",
        ])
        .arg("--screenshots")
        .arg(&dir)
        .current_dir(&root)
        .status()
        .expect("start vile-app");
    assert!(status.success(), "vile-app --screenshots failed: {status}");
    for name in [
        "shell-light.png",
        "shell-dark.png",
        "board-rotated.png",
        "board-selected.png",
        "inspector-selected.png",
        "board-zoomed.png",
        "layer-bar-rename.png",
        "picker-category.png",
        "picker-search.png",
        "keycode-dialog.png",
        "changes-sheet.png",
        "shortcuts-sheet.png",
        "picker-builder-layers.png",
        "picker-builder-modifiers.png",
        "apply-review-dark.png",
        "apply-review-light.png",
        "apply-hold-dark.png",
        "workspace-combos-dark.png",
        "workspace-macros-dark.png",
        "workspace-overrides-dark.png",
        "board-combo-overlays-dark.png",
        "board-matrix-dark.png",
        "workspace-compact-dark.png",
        "board-knobs-dark.png",
        "empty.png",
        "combos-clean.png",
        "changes-clean.png",
        "tap-dance.png",
        "alt-repeat.png",
        "small-board.png",
        "small-overrides.png",
        "split-overrides.png",
        "wide-overrides.png",
        "wide-combos.png",
        "wide-macros.png",
        "wide-tap.png",
        "wide-alt.png",
        "wide-inspection.png",
        "standard-inspection.png",
        "small-inspection.png",
        "palette.png",
        "layer-menu.png",
        "choose-layer.png",
        "rename.png",
        "key-menu.png",
        "trigger.png",
        "unsaved.png",
        "journals.png",
        "keyboard-open.png",
        "keyboard-compare.png",
        "keyboard-write.png",
    ] {
        let path = dir.join(name);
        let len = std::fs::metadata(&path)
            .unwrap_or_else(|e| panic!("{}: {e}", path.display()))
            .len();
        assert!(len > 0, "{} is empty", path.display());
    }
}
