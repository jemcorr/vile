//! The `vile device` commands through the real binary, against simulated
//! keyboards. Needs the `sim` feature:
//! `cargo test -p vile-cli --features sim --test device`.
#![cfg(feature = "sim")]
use std::path::PathBuf;

use assert_cmd::Command;
use predicates::str::contains;

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures")
        .join(name)
}

fn vile(sim: &str) -> Command {
    let mut cmd = Command::cargo_bin("vile").expect("vile binary");
    cmd.env("VILE_SIM", sim);
    cmd
}

fn owner() -> String {
    format!("corne-owner={}", fixture("corne.vil").display())
}

#[test]
fn list_read_and_compare_through_the_binary() {
    vile(&owner())
        .args(["device", "list"])
        .assert()
        .success()
        .stdout(contains("sim:0  4653:0004  Corne v4"))
        .stdout(contains("1 request(s) sent, all reads; no write was sent"));

    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("read1");
    vile(&owner())
        .args(["device", "read", "--output"])
        .arg(&out)
        .assert()
        .success()
        .stdout(contains("Close Vial"))
        .stdout(contains("consistent: yes"))
        .stdout(contains("no write was sent"));
    assert_eq!(
        std::fs::read(out.join("layout.vil")).unwrap(),
        std::fs::read(fixture("corne.vil")).unwrap()
    );

    vile(&owner())
        .args(["device", "compare"])
        .arg(fixture("corne.vil"))
        .assert()
        .success()
        .stdout(contains("Result: equal"));
}

#[test]
fn two_keyboards_need_an_explicit_path() {
    let two = format!("{},{}", owner(), owner());
    let dir = tempfile::tempdir().unwrap();
    vile(&two)
        .args(["device", "read", "--output"])
        .arg(dir.path().join("read"))
        .assert()
        .failure()
        .stderr(contains("--path"));
    vile(&two)
        .args(["device", "read", "--path", "sim:1", "--output"])
        .arg(dir.path().join("read"))
        .assert()
        .success();
}

#[test]
fn reduced_firmware_compares_as_unsupported() {
    vile("crkbd-vial-reduced")
        .args(["device", "compare", "--json"])
        .arg(fixture("corne.vil"))
        .assert()
        .success()
        .stdout(contains("\"unsupported_by_device\""));
}

/// The digest a `write-key` run without --approve printed.
fn digest(stdout: &[u8]) -> String {
    let text = String::from_utf8_lossy(stdout);
    text.lines()
        .find_map(|l| l.strip_prefix("Plan digest: "))
        .expect("a plan digest")
        .to_string()
}

fn write_key(sim: &str, code: &str, journal: &std::path::Path) -> Command {
    let mut cmd = vile(sim);
    cmd.args([
        "device",
        "write-key",
        "--layer",
        "5",
        "--row",
        "0",
        "--col",
        "1",
        "--code",
        code,
        "--journal",
    ])
    .arg(journal);
    cmd
}

#[test]
fn write_key_reviews_then_writes_one_key_with_a_journal() {
    let dir = tempfile::tempdir().unwrap();
    let journal = dir.path().join("journal");
    let review = write_key(&owner(), "KC_F24", &journal)
        .assert()
        .success()
        .stdout(contains("Change: layer 5 r0c1: KC_TRNS -> KC_F24"))
        .stdout(contains("--approve"))
        .stdout(contains("0 write(s)"));
    let digest = digest(&review.get_output().stdout);
    assert!(!journal.exists(), "a review creates nothing");

    write_key(&owner(), "KC_F24", &journal)
        .args(["--approve", &digest])
        .assert()
        .success()
        .stdout(contains("Write: verified by read-back."))
        .stdout(contains("layer 5 r0c1: verified"))
        .stdout(contains(", 1 write(s)."))
        .stdout(contains("Synchronized"));
    let events = std::fs::read_to_string(journal.join("events.jsonl")).unwrap();
    assert!(events.contains("\"intent\"") && events.contains("\"verified\""));
    assert!(journal.join("backup.vil").exists());

    // The journal directory must be new.
    write_key(&owner(), "KC_F24", &journal)
        .args(["--approve", &digest])
        .assert()
        .failure()
        .stderr(contains("exists"));
}

#[test]
fn write_key_restores_the_original_value() {
    // A keyboard that holds KC_F24 at layer 5 r0c1, as after the write.
    let dir = tempfile::tempdir().unwrap();
    let mut vil: serde_json::Value =
        serde_json::from_slice(&std::fs::read(fixture("corne.vil")).unwrap()).unwrap();
    vil["layout"][5][0][1] = "KC_F24".into();
    let file = dir.path().join("after.vil");
    std::fs::write(&file, serde_json::to_vec(&vil).unwrap()).unwrap();
    let sim = format!("corne-owner={}", file.display());
    let journal = dir.path().join("restore");
    let review = write_key(&sim, "KC_TRNS", &journal)
        .assert()
        .success()
        .stdout(contains("Change: layer 5 r0c1: KC_F24 -> KC_TRNS"));
    let digest = digest(&review.get_output().stdout);
    write_key(&sim, "KC_TRNS", &journal)
        .args(["--approve", &digest])
        .assert()
        .success()
        .stdout(contains("Synchronized"));
}

#[test]
fn write_key_refuses_a_stale_or_wrong_approval() {
    let dir = tempfile::tempdir().unwrap();
    let journal = dir.path().join("journal");
    write_key(&owner(), "KC_F24", &journal)
        .args(["--approve", "0000"])
        .assert()
        .failure()
        .stderr(contains("nothing was written"));
    assert!(!journal.exists());
}

#[test]
fn write_key_refuses_everything_outside_a_test_layer_key() {
    let dir = tempfile::tempdir().unwrap();
    let j = dir.path().join("j");
    let run = |layer: &str, row: &str, col: &str, code: &str| {
        let mut cmd = vile(&owner());
        cmd.args([
            "device",
            "write-key",
            "--layer",
            layer,
            "--row",
            row,
            "--col",
            col,
            "--code",
            code,
            "--journal",
        ])
        .arg(&j);
        cmd.assert().failure()
    };
    // Layer 0 holds real keys and is reachable.
    run("0", "0", "1", "KC_F24").stderr(contains("not a test layer"));
    // Layer 1 is reachable through TO(1) on layer 0.
    run("1", "0", "1", "KC_F24").stderr(contains("not a test layer"));
    // A firmware keycode needs an unlocked keyboard.
    run("5", "0", "1", "QK_BOOT").stderr(contains("needs unlock (M4)"));
    // A matrix position the layout does not use.
    let vil: serde_json::Value =
        serde_json::from_slice(&std::fs::read(fixture("corne.vil")).unwrap()).unwrap();
    let (row, col) = (0..8)
        .flat_map(|r| (0..7).map(move |c| (r, c)))
        .find(|&(r, c)| vil["layout"][5][r][c] == -1)
        .unwrap();
    run("5", &row.to_string(), &col.to_string(), "KC_F24")
        .stderr(contains("not a key of the layout"));
    // No layer 10.
    run("10", "0", "1", "KC_F24").stderr(contains("no layer 10"));
    assert!(!j.exists(), "a refusal creates nothing");
}

/// The owner's board since 2026-12-04: `QK_BOOT` at layer 6 r0c0, reached
/// through `TO(6)` on layer 0.
fn with_boot_key(dir: &std::path::Path, extra: impl FnOnce(&mut serde_json::Value)) -> String {
    let mut vil: serde_json::Value =
        serde_json::from_slice(&std::fs::read(fixture("corne.vil")).unwrap()).unwrap();
    assert_eq!(vil["layout"][0][4][6], "TO(6)");
    vil["layout"][6][0][0] = "QK_BOOT".into();
    extra(&mut vil);
    let file = dir.join("boot.vil");
    std::fs::write(&file, serde_json::to_vec(&vil).unwrap()).unwrap();
    format!("corne-owner={}", file.display())
}

fn write_at(sim: &str, at: [&str; 3], code: &str, journal: &std::path::Path) -> Command {
    let mut cmd = vile(sim);
    cmd.args([
        "device",
        "write-key",
        "--layer",
        at[0],
        "--row",
        at[1],
        "--col",
        at[2],
        "--code",
        code,
        "--journal",
    ])
    .arg(journal);
    cmd
}

#[test]
fn write_key_never_writes_over_or_beside_qk_boot() {
    let dir = tempfile::tempdir().unwrap();
    let j = dir.path().join("j");
    let sim = with_boot_key(dir.path(), |_| {});
    // The bootloader key itself.
    write_at(&sim, ["6", "0", "0"], "KC_TRNS", &j)
        .assert()
        .failure()
        .stderr(contains("holds QK_BOOT"));
    // Another key on its layer.
    write_at(&sim, ["6", "0", "1"], "KC_F24", &j)
        .assert()
        .failure()
        .stderr(contains("holds QK_BOOT"));
    // A layer that would otherwise be a test layer: all KC_TRNS and
    // unreachable, but holding QK_BOOT.
    let sim = with_boot_key(dir.path(), |v| v["layout"][4][0][0] = "QK_BOOT".into());
    write_at(&sim, ["4", "0", "1"], "KC_F24", &j)
        .assert()
        .failure()
        .stderr(contains("holds QK_BOOT"));
    // The bootloader key on an otherwise empty, unreachable layer.
    let sim = with_boot_key(dir.path(), |v| v["layout"][4][0][1] = "QK_BOOT".into());
    write_at(&sim, ["4", "0", "1"], "KC_TRNS", &j)
        .assert()
        .failure()
        .stderr(contains("needs unlock (M4)"));
    assert!(!j.exists(), "a refusal creates nothing");
}

#[test]
fn write_key_still_writes_a_test_layer_on_a_board_with_qk_boot() {
    let dir = tempfile::tempdir().unwrap();
    let sim = with_boot_key(dir.path(), |_| {});
    let journal = dir.path().join("journal");
    let review = write_key(&sim, "KC_F24", &journal).assert().success();
    let digest = digest(&review.get_output().stdout);
    write_key(&sim, "KC_F24", &journal)
        .args(["--approve", &digest])
        .assert()
        .success()
        .stdout(contains("Synchronized"));
}

#[test]
fn write_key_refuses_an_unlocked_keyboard() {
    let dir = tempfile::tempdir().unwrap();
    let journal = dir.path().join("journal");
    write_key(&owner(), "KC_F24", &journal)
        .env("VILE_SIM_UNLOCKED", "1")
        .assert()
        .failure()
        .stderr(contains("replug it to relock it"));
    assert!(!journal.exists());
}
