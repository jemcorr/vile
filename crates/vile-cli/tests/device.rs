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
        .stdout(contains(
            "Write: verified by read-back and by a full read of the keyboard.",
        ))
        .stdout(contains("layer 5 r0c1: verified"))
        .stdout(contains(", 1 write(s)."))
        .stdout(contains("Synchronized"));
    // The verdict follows the whole-keyboard reconciliation.
    let text = String::from_utf8(
        write_key(&owner(), "KC_F24", &dir.path().join("again"))
            .args(["--approve", &digest])
            .assert()
            .success()
            .get_output()
            .stdout
            .clone(),
    )
    .unwrap();
    let field = text.find("layer 5 r0c1: verified").unwrap();
    let verdict = text.find("Write: verified").unwrap();
    assert!(field < verdict, "{text}");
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
    run("5", "0", "1", "QK_BOOT").stderr(contains("needs unlock"));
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
        .stderr(contains("needs unlock"));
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

/// The batch runbook's keys, as Vial names them.
const BATCH: &[(usize, &str)] = &[
    (2, "KC_F21"),
    (3, "KC_F22"),
    (4, "LSFT(KC_F23)"),
    (5, "LCTL_T(KC_F24)"),
];

/// A copy of `from` with `edit` applied, written to `dir/name`.
fn vil_with(
    from: &std::path::Path,
    dir: &std::path::Path,
    name: &str,
    edit: impl FnOnce(&mut serde_json::Value),
) -> PathBuf {
    let mut vil: serde_json::Value = serde_json::from_slice(&std::fs::read(from).unwrap()).unwrap();
    edit(&mut vil);
    let file = dir.join(name);
    std::fs::write(&file, serde_json::to_vec(&vil).unwrap()).unwrap();
    file
}

fn apply(sim: &str, file: &std::path::Path, journal: &std::path::Path) -> Command {
    let mut cmd = vile(sim);
    cmd.args(["device", "apply"])
        .arg(file)
        .arg("--journal")
        .arg(journal);
    cmd
}

fn batch_file(dir: &std::path::Path) -> PathBuf {
    vil_with(&fixture("corne.vil"), dir, "batch.vil", |v| {
        for &(layer, code) in BATCH {
            v["layout"][layer][0][1] = code.into();
        }
    })
}

#[test]
fn apply_reviews_then_writes_a_batch_and_restores_it() {
    let dir = tempfile::tempdir().unwrap();
    let file = batch_file(dir.path());
    let journal = dir.path().join("journal");
    let review = apply(&owner(), &file, &journal)
        .args(["--sections", "keymap"])
        .assert()
        .success()
        .stdout(contains("Applying the keymap of"))
        .stdout(contains("4 writes:"))
        .stdout(contains("Change: layer 2 r0c1: KC_TRNS -> KC_F21"))
        .stdout(contains("Change: layer 4 r0c1: KC_TRNS -> LSFT(KC_F23)"))
        .stdout(contains("Change: layer 5 r0c1: KC_TRNS -> LCTL_T(KC_F24)"))
        .stdout(contains(", 0 write(s)."));
    let batch_digest = digest(&review.get_output().stdout);
    assert!(!journal.exists());
    apply(&owner(), &file, &journal)
        .args(["--sections", "keymap"])
        .args(["--approve", &batch_digest])
        .assert()
        .success()
        .stdout(contains(
            "Write: verified by read-back and by a full read of the keyboard.",
        ))
        .stdout(contains("layer 5 r0c1: verified"))
        .stdout(contains(", 4 write(s)."))
        .stdout(contains("Synchronized"));

    // The keyboard after the batch, restored from the original file.
    let sim = format!("corne-owner={}", file.display());
    let restore = dir.path().join("restore");
    let review = apply(&sim, &fixture("corne.vil"), &restore)
        .args(["--sections", "keymap"])
        .assert()
        .success()
        .stdout(contains("Change: layer 3 r0c1: KC_F22 -> KC_TRNS"));
    let restore_digest = digest(&review.get_output().stdout);
    apply(&sim, &fixture("corne.vil"), &restore)
        .args(["--sections", "keymap"])
        .args(["--approve", &restore_digest])
        .assert()
        .success()
        .stdout(contains(", 4 write(s)."))
        .stdout(contains("Synchronized"));
}

#[test]
fn apply_writes_only_the_keymap_of_the_file() {
    let dir = tempfile::tempdir().unwrap();
    // A key and a combo differ; only the key is planned.
    let file = vil_with(&fixture("corne.vil"), dir.path(), "f.vil", |v| {
        v["layout"][5][0][1] = "KC_F24".into();
        v["combo"][0] = serde_json::json!(["KC_A", "KC_B", "KC_NO", "KC_NO", "KC_C"]);
    });
    apply(&owner(), &file, &dir.path().join("j"))
        .args(["--sections", "keymap"])
        .assert()
        .success()
        .stdout(contains("1 writes:"))
        .stdout(contains("not written"));
}

#[test]
fn apply_writes_nothing_for_the_keyboards_own_keymap() {
    let dir = tempfile::tempdir().unwrap();
    apply(&owner(), &fixture("corne.vil"), &dir.path().join("j"))
        .args(["--sections", "keymap"])
        .assert()
        .success()
        .stdout(contains("Nothing to write"))
        .stdout(contains(", 0 write(s)."));
}

#[test]
fn apply_requires_sections() {
    let dir = tempfile::tempdir().unwrap();
    let journal = dir.path().join("j");
    apply(&owner(), &fixture("corne.vil"), &journal)
        .assert()
        .failure()
        .stderr(contains("--sections"));
    assert!(!journal.exists());
}

#[test]
fn apply_refuses_firmware_keycodes_unlocked_keyboards_and_other_shapes() {
    let dir = tempfile::tempdir().unwrap();
    let j = dir.path().join("j");
    // Writing QK_BOOT.
    let file = vil_with(&fixture("corne.vil"), dir.path(), "boot.vil", |v| {
        v["layout"][5][0][1] = "QK_BOOT".into();
    });
    apply(&owner(), &file, &j)
        .args(["--sections", "keymap"])
        .assert()
        .failure()
        .stderr(contains("needs unlock"));
    // Overwriting QK_BOOT; a file that keeps it plans nothing for it.
    let sim = with_boot_key(dir.path(), |_| {});
    apply(&sim, &fixture("corne.vil"), &j)
        .args(["--sections", "keymap"])
        .assert()
        .failure()
        .stderr(contains("needs unlock"));
    let keeps = vil_with(&fixture("corne.vil"), dir.path(), "keeps.vil", |v| {
        v["layout"][6][0][0] = "QK_BOOT".into();
        v["layout"][5][0][1] = "KC_F24".into();
    });
    apply(&sim, &keeps, &j)
        .args(["--sections", "keymap"])
        .assert()
        .success()
        .stdout(contains("1 writes:"));
    // An unlocked keyboard.
    apply(&owner(), &batch_file(dir.path()), &j)
        .args(["--sections", "keymap"])
        .env("VILE_SIM_UNLOCKED", "1")
        .assert()
        .failure()
        .stderr(contains("replug it to relock it"));
    // Another layer count.
    let fewer = vil_with(&fixture("corne.vil"), dir.path(), "fewer.vil", |v| {
        v["layout"].as_array_mut().unwrap().pop();
        v["encoder_layout"].as_array_mut().unwrap().pop();
    });
    apply(&owner(), &fewer, &j)
        .args(["--sections", "keymap"])
        .assert()
        .failure()
        .stderr(contains("layers"));
    // Another keyboard, or another protocol version.
    let other = vil_with(&fixture("corne.vil"), dir.path(), "other.vil", |v| {
        v["uid"] = 1.into();
    });
    apply(&owner(), &other, &j)
        .args(["--sections", "keymap"])
        .assert()
        .failure()
        .stderr(contains("not this keyboard"));
    let older = vil_with(&fixture("corne.vil"), dir.path(), "older.vil", |v| {
        v["via_protocol"] = 8.into();
    });
    apply(&owner(), &older, &j)
        .args(["--sections", "keymap"])
        .assert()
        .failure()
        .stderr(contains("keycode numbers differ"));
    assert!(!j.exists(), "nothing was journaled");
}

/// The combo runbook's file: combo 4 is KC_F21 + KC_F22 -> KC_F23.
fn combo_file(dir: &std::path::Path) -> PathBuf {
    vil_with(&fixture("corne.vil"), dir, "combo.vil", |v| {
        v["combo"][4] = serde_json::json!(["KC_F21", "KC_F22", "KC_NO", "KC_NO", "KC_F23"]);
        // Sections that are not chosen are not written.
        v["layout"][5][0][1] = "KC_F24".into();
        v["settings"]["7"] = 151.into();
    })
}

#[test]
fn apply_writes_a_combo_and_restores_it() {
    let dir = tempfile::tempdir().unwrap();
    let file = combo_file(dir.path());
    let journal = dir.path().join("journal");
    let review = apply(&owner(), &file, &journal)
        .args(["--sections", "combos"])
        .assert()
        .success()
        .stdout(contains("Applying the combos of"))
        .stdout(contains("keymap, tap dance, key overrides, alt repeat keys, settings, encoders, layout options, macros are not written"))
        .stdout(contains("1 writes:"))
        .stdout(contains(
            "Change: combo 4: [] -> KC_NO  =>  [KC_F21 + KC_F22] -> KC_F23",
        ))
        .stdout(contains(", 0 write(s)."));
    let combo_digest = digest(&review.get_output().stdout);
    apply(&owner(), &file, &journal)
        .args(["--sections", "combos", "--approve", &combo_digest])
        .assert()
        .success()
        .stdout(contains("combo 4: verified"))
        .stdout(contains(", 1 write(s)."))
        .stdout(contains("Synchronized"));

    let sim = format!("corne-owner={}", file.display());
    let restore = dir.path().join("restore");
    let review = apply(&sim, &fixture("corne.vil"), &restore)
        .args(["--sections", "combos"])
        .assert()
        .success()
        .stdout(contains("1 writes:"));
    let restore_digest = digest(&review.get_output().stdout);
    apply(&sim, &fixture("corne.vil"), &restore)
        .args(["--sections", "combos", "--approve", &restore_digest])
        .assert()
        .success()
        .stdout(contains(", 1 write(s)."))
        .stdout(contains("Synchronized"));
}

#[test]
fn apply_writes_settings_and_several_sections() {
    let dir = tempfile::tempdir().unwrap();
    let file = combo_file(dir.path());
    let journal = dir.path().join("journal");
    apply(&owner(), &file, &journal)
        .args(["--sections", "settings"])
        .assert()
        .success()
        .stdout(contains("1 writes:"))
        .stdout(contains("Change: setting 7: 150  =>  151"));
    let review = apply(&owner(), &file, &journal)
        .args(["--sections", "keymap,combos,settings"])
        .assert()
        .success()
        .stdout(contains("Applying the keymap, combos, settings of"))
        .stdout(contains("3 writes:"));
    let all = digest(&review.get_output().stdout);
    apply(&owner(), &file, &journal)
        .args(["--sections", "settings,combos,keymap", "--approve", &all])
        .assert()
        .success()
        .stdout(contains("setting 7: verified"))
        .stdout(contains(", 3 write(s)."))
        .stdout(contains("Synchronized"));
}

#[test]
fn apply_refuses_firmware_keycodes_in_entries_and_untyped_settings() {
    let dir = tempfile::tempdir().unwrap();
    let j = dir.path().join("j");
    let boot = vil_with(&fixture("corne.vil"), dir.path(), "boot.vil", |v| {
        v["combo"][4] = serde_json::json!(["KC_F21", "KC_F22", "KC_NO", "KC_NO", "QK_BOOT"]);
    });
    apply(&owner(), &boot, &j)
        .args(["--sections", "combos"])
        .assert()
        .failure()
        .stderr(contains("needs unlock"));
    let reboot = vil_with(&fixture("corne.vil"), dir.path(), "reboot.vil", |v| {
        v["tap_dance"][0][0] = "QK_REBOOT".into();
    });
    apply(&owner(), &reboot, &j)
        .args(["--sections", "tap-dance"])
        .assert()
        .failure()
        .stderr(contains("needs unlock"));
    // A setting out of its type's range.
    let flag = vil_with(&fixture("corne.vil"), dir.path(), "flag.vil", |v| {
        v["settings"]["22"] = 2.into();
    });
    apply(&owner(), &flag, &j)
        .args(["--sections", "settings"])
        .assert()
        .failure()
        .stderr(contains("setting 22 holds 0-1, not 2"));
    // An unlocked keyboard.
    apply(&owner(), &combo_file(dir.path()), &j)
        .args(["--sections", "combos"])
        .env("VILE_SIM_UNLOCKED", "1")
        .assert()
        .failure()
        .stderr(contains("replug it to relock it"));
    // A file without the section.
    let none = vil_with(&fixture("corne.vil"), dir.path(), "none.vil", |v| {
        v.as_object_mut().unwrap().remove("combo");
    });
    apply(&owner(), &none, &j)
        .args(["--sections", "combos"])
        .assert()
        .failure()
        .stderr(contains("has no combo section"));
    assert!(!j.exists(), "nothing was journaled");
}

#[test]
fn apply_unlock_writes_qk_boot_and_locks_again() {
    let dir = tempfile::tempdir().unwrap();
    let file = vil_with(&fixture("corne.vil"), dir.path(), "boot.vil", |v| {
        v["layout"][6][0][0] = "QK_BOOT".into();
    });
    let review = apply(&owner(), &file, &dir.path().join("j"))
        .args(["--sections", "keymap"])
        .arg("--unlock")
        .assert()
        .success()
        .stdout(contains(
            "Unlock: 1 field(s) write the macro buffer or write or overwrite",
        ))
        .stdout(contains(
            "hold r0c0 (KC_NO on layer 0) and r0c1 (KC_B on layer 0)",
        ))
        .stdout(contains(", 0 write(s)."));
    let d = digest(&review.get_output().stdout);
    // Keys held: unlocked, written, read back, locked, synchronized.
    apply(&owner(), &file, &dir.path().join("j1"))
        .args(["--sections", "keymap"])
        .env("VILE_SIM_HOLD_UNLOCK", "1")
        .args(["--unlock", "--approve", &d])
        .assert()
        .success()
        .stdout(contains("Hold r0c0"))
        .stdout(contains("Unlocking: 10 of 50 polls left."))
        .stdout(contains("Unlocked. You can release the keys."))
        .stdout(contains("Locked again"))
        .stdout(contains("layer 6 r0c0: verified"))
        .stdout(contains("1 write(s), 52 unlock command(s)."))
        .stdout(contains("Synchronized"));
    // Keys never held: timeout, nothing written.
    apply(&owner(), &file, &dir.path().join("j2"))
        .args(["--sections", "keymap"])
        .args(["--unlock", "--approve", &d])
        .assert()
        .failure()
        .stdout(contains("0 write(s), 201 unlock command(s)."))
        .stderr(contains("did not unlock within 30 s"))
        .stderr(contains("replug"))
        .stderr(contains("Nothing was written"));
}

#[test]
fn apply_unlock_overwrites_qk_boot_and_refuses_misuse() {
    let dir = tempfile::tempdir().unwrap();
    // Overwriting the board's QK_BOOT with the fixture's KC_TRNS.
    let sim = with_boot_key(dir.path(), |_| {});
    let review = apply(&sim, &fixture("corne.vil"), &dir.path().join("j"))
        .args(["--sections", "keymap"])
        .arg("--unlock")
        .assert()
        .success();
    let d = digest(&review.get_output().stdout);
    apply(&sim, &fixture("corne.vil"), &dir.path().join("j1"))
        .args(["--sections", "keymap"])
        .env("VILE_SIM_HOLD_UNLOCK", "1")
        .args(["--unlock", "--approve", &d])
        .assert()
        .success()
        .stdout(contains("Locked again"))
        .stdout(contains("Synchronized"));
    // --unlock on a plan without a firmware keycode.
    let batch = batch_file(dir.path());
    apply(&owner(), &batch, &dir.path().join("j2"))
        .args(["--sections", "keymap"])
        .arg("--unlock")
        .assert()
        .failure()
        .stderr(contains(
            "--unlock is for plans with a firmware or reset keycode",
        ));
    // A keyboard left unlocked by another program.
    let file = vil_with(&fixture("corne.vil"), dir.path(), "boot.vil", |v| {
        v["layout"][6][0][0] = "QK_BOOT".into();
    });
    apply(&owner(), &file, &dir.path().join("j3"))
        .args(["--sections", "keymap"])
        .env("VILE_SIM_UNLOCKED", "1")
        .arg("--unlock")
        .assert()
        .failure()
        .stderr(contains("the keyboard is unlocked"));
}

/// The M4 runbook's file: an encoder cell, the layout options and macro 5.
fn m4_file(dir: &std::path::Path) -> PathBuf {
    vil_with(&fixture("corne.vil"), dir, "m4.vil", |v| {
        v["encoder_layout"][1][0][1] = "KC_F21".into();
        v["layout_options"] = 1.into();
        v["macro"][5] = serde_json::json!([["text", "vile"]]);
    })
}

fn restore(sim: &str, from: &std::path::Path, journal: &std::path::Path) -> Command {
    let mut cmd = vile(sim);
    cmd.args(["device", "restore", "--from"])
        .arg(from)
        .arg("--journal")
        .arg(journal);
    cmd
}

#[test]
fn apply_writes_encoders_layout_options_and_macros_then_restores_them() {
    let dir = tempfile::tempdir().unwrap();
    let file = m4_file(dir.path());
    let sections = ["--sections", "encoders,layout-options,macros"];
    // Without --unlock the macro steps are refused.
    apply(&owner(), &file, &dir.path().join("j0"))
        .args(sections)
        .assert()
        .failure()
        .stderr(contains("macro buffer"));
    let review = apply(&owner(), &file, &dir.path().join("j0"))
        .args(sections)
        .arg("--unlock")
        .assert()
        .success()
        .stdout(contains("Applying the encoders, layout options, macros of"))
        .stdout(contains("Macro buffer: steps"))
        .stdout(contains("one byte at a time"))
        .stdout(contains(", 0 write(s)."));
    let d = digest(&review.get_output().stdout);
    let journal = dir.path().join("j1");
    apply(&owner(), &file, &journal)
        .env("VILE_SIM_HOLD_UNLOCK", "1")
        .args(sections)
        .args(["--unlock", "--approve", &d])
        .assert()
        .success()
        .stdout(contains("Locked again"))
        .stdout(contains("Synchronized"));

    // The keyboard now holds the file: restore the journal's backup.
    let sim = format!("corne-owner={}", file.display());
    let review = restore(&sim, &journal, &dir.path().join("r"))
        .arg("--unlock")
        .assert()
        .success()
        .stdout(contains("Restoring the fields the journal"))
        .stdout(contains("Change: layer 1 encoder 0 cw: KC_F21 -> KC_TRNS"))
        .stdout(contains(", 0 write(s)."));
    let d = digest(&review.get_output().stdout);
    restore(&sim, &journal, &dir.path().join("r"))
        .env("VILE_SIM_HOLD_UNLOCK", "1")
        .args(["--unlock", "--approve", &d])
        .assert()
        .success()
        .stdout(contains("Locked again"))
        .stdout(contains("Synchronized"));
}
