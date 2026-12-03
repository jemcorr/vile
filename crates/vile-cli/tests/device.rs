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
