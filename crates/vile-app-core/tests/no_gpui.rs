//! vile-app-core must never depend on GPUI, directly or transitively.

use std::process::Command;

#[test]
fn no_gpui_in_normal_dependencies() {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_owned());
    let output = Command::new(cargo)
        .args([
            "tree",
            "-p",
            "vile-app-core",
            "-e",
            "normal",
            "--prefix",
            "none",
        ])
        .output()
        .expect("run cargo tree");
    assert!(
        output.status.success(),
        "cargo tree failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let tree = String::from_utf8(output.stdout).expect("utf-8 cargo tree output");
    let offenders: Vec<&str> = tree.lines().filter(|l| l.starts_with("gpui")).collect();
    assert!(
        offenders.is_empty(),
        "vile-app-core depends on gpui: {offenders:?}"
    );
}
