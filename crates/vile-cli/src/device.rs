//! `vile device`: list, read and compare connected Vial keyboards, and the
//! two commands that write, after review and approval, with a recovery
//! journal: `write-key` (one keycode to one key on an unreachable,
//! all-KC_TRNS test layer) and `apply` (chosen sections of a `.vil` file,
//! with `--unlock` for firmware and reset keycodes). vile-device cannot
//! build a reset, save or bootloader request.
use std::io::Write;
use std::path::Path;

use anyhow::{Context as _, Result, anyhow, bail};
use vile_core::Document;
use vile_device::{
    Comparison, DeviceBackend, DeviceDescriptor, DomainComparison, HidBackend, ReadLimits,
    Recording, Snapshot, compare, read_snapshot, select,
};

use crate::args::DeviceCommand;

const CLOSE_VIAL: &str = "Close Vial and any other keyboard tool before reading.";

/// Real HID, or with the `sim` feature and `VILE_SIM` set, simulated
/// keyboards: `VILE_SIM=profile[=file.vil][,profile[=file.vil]...]`.
/// `VILE_SIM_UNLOCKED` leaves them unlocked; `VILE_SIM_HOLD_UNLOCK` holds
/// their unlock keys.
pub fn backend() -> Result<Box<dyn DeviceBackend>> {
    #[cfg(feature = "sim")]
    if let Ok(spec) = std::env::var("VILE_SIM") {
        return sim_backend(&spec);
    }
    // Without the sim feature, VILE_SIM must not fall through to real HID:
    // a rehearsal meant for the simulator would reach a real keyboard.
    #[cfg(not(feature = "sim"))]
    if std::env::var_os("VILE_SIM").is_some() {
        bail!(
            "VILE_SIM is set, but this vile was built without the sim feature; rebuild with --features sim, or unset VILE_SIM to use real keyboards"
        );
    }
    Ok(Box::new(
        HidBackend::new().map_err(|e| anyhow!("cannot start HID: {e}"))?,
    ))
}

#[cfg(feature = "sim")]
fn sim_backend(spec: &str) -> Result<Box<dyn DeviceBackend>> {
    use vile_sim::{Profile, SimBackend, SimKeyboard, shared};
    let mut backend = SimBackend::new();
    for part in spec.split(',').filter(|p| !p.is_empty()) {
        let (name, file) = match part.split_once('=') {
            Some((name, file)) => (name, Some(file)),
            None => (part, None),
        };
        if !Profile::names().contains(&name) {
            bail!(
                "unknown simulator profile {name}; known: {}",
                Profile::names().join(", ")
            );
        }
        let mut keyboard = match file {
            Some(file) => {
                let (doc, _) = Document::load(Path::new(file))?;
                SimKeyboard::from_document(Profile::named(name), &doc).map_err(|e| anyhow!(e))?
            }
            None => SimKeyboard::blank(Profile::named(name)),
        };
        // As Vial leaves a keyboard after writing a firmware keycode.
        keyboard.state_mut().unlocked = std::env::var_os("VILE_SIM_UNLOCKED").is_some();
        keyboard.hold_unlock_keys(std::env::var_os("VILE_SIM_HOLD_UNLOCK").is_some());
        backend.add(shared(keyboard));
    }
    Ok(Box::new(backend))
}

fn footer(out: &mut dyn Write, requests: usize) -> Result<()> {
    writeln!(
        out,
        "{requests} request(s) sent, all reads; no write was sent to any keyboard."
    )?;
    Ok(())
}

pub fn run(op: DeviceCommand, backend: &mut dyn DeviceBackend, out: &mut dyn Write) -> Result<()> {
    match op {
        DeviceCommand::List { json } => list(backend, json, out),
        DeviceCommand::Read { path, output } => read(backend, path.as_deref(), &output, out),
        DeviceCommand::Compare { file, path, json } => {
            compare_file(backend, &file, path.as_deref(), json, out)
        }
        DeviceCommand::WriteKey {
            path,
            layer,
            row,
            col,
            code,
            journal,
            approve,
        } => crate::write::run(
            backend,
            &crate::write::Request {
                path,
                target: crate::write::Target::Key {
                    layer,
                    row,
                    col,
                    code,
                },
                journal,
                approve,
                unlock: false,
            },
            out,
        ),
        DeviceCommand::Apply {
            file,
            sections,
            path,
            journal,
            approve,
            unlock,
        } => crate::write::run(
            backend,
            &crate::write::Request {
                path,
                target: crate::write::Target::File { file, sections },
                journal,
                approve,
                unlock,
            },
            out,
        ),
    }
}

fn list(backend: &mut dyn DeviceBackend, json: bool, out: &mut dyn Write) -> Result<()> {
    let devices = backend.list().map_err(|e| anyhow!(e))?;
    let requests = devices.iter().map(|d| d.requests).sum();
    if json {
        serde_json::to_writer_pretty(&mut *out, &devices)?;
        writeln!(out)?;
        return Ok(());
    }
    if devices.is_empty() {
        writeln!(out, "No Vial keyboard found.")?;
    }
    for device in &devices {
        writeln!(out, "{}", describe(device))?;
    }
    footer(out, requests)
}

fn describe(d: &DeviceDescriptor) -> String {
    let mut line = format!(
        "{}  {:04x}:{:04x}  {}",
        d.path,
        d.vendor_id,
        d.product_id,
        d.product.as_deref().unwrap_or("(no product name)")
    );
    if let Some(uid) = d.uid {
        line.push_str(&format!("  uid {uid}"));
    }
    if let Some(protocol) = d.vial_protocol {
        line.push_str(&format!("  vial protocol {protocol}"));
    }
    if let Some(error) = &d.error {
        line.push_str(&format!("\n    cannot read: {error}"));
    }
    line
}

/// One read: the snapshot or its error, the device, every request sent
/// (listing included) and the read's exchange log.
struct Outcome {
    result: Result<Snapshot>,
    device: DeviceDescriptor,
    requests: usize,
    log: String,
}

/// Lists, selects and reads one keyboard.
fn snapshot(backend: &mut dyn DeviceBackend, path: Option<&str>) -> Result<Outcome> {
    let devices = backend.list().map_err(|e| anyhow!(e))?;
    let listed: usize = devices.iter().map(|d| d.requests).sum();
    let device = select(&devices, path).map_err(|e| anyhow!(e))?.clone();
    let mut transport = backend.open(&device.path).map_err(|e| anyhow!(e))?;
    let mut recording = Recording::new(transport.as_mut());
    let result = read_snapshot(
        &mut recording,
        device.connection(backend.name()),
        ReadLimits::default(),
    )
    .map_err(|e| anyhow!("reading {} failed: {e}", device.path));
    Ok(Outcome {
        result,
        device,
        requests: listed + recording.log.len(),
        log: recording.text(),
    })
}

fn read(
    backend: &mut dyn DeviceBackend,
    path: Option<&str>,
    dir: &Path,
    out: &mut dyn Write,
) -> Result<()> {
    writeln!(out, "{CLOSE_VIAL}")?;
    let snapshot_path = dir.join("snapshot.json");
    let layout_path = dir.join("layout.vil");
    let log_path = dir.join("exchanges.txt");
    for existing in [&snapshot_path, &layout_path, &log_path] {
        if existing.exists() {
            bail!("{} exists; choose another directory", existing.display());
        }
    }
    let Outcome {
        result,
        device,
        requests,
        log,
    } = snapshot(backend, path)?;
    let snapshot = match result {
        Ok(snapshot) => snapshot,
        Err(e) => {
            footer(out, requests)?;
            return Err(e);
        }
    };
    std::fs::create_dir_all(dir).with_context(|| format!("cannot create {}", dir.display()))?;
    vile_core::io::write_atomic(&snapshot_path, &snapshot.to_json())
        .with_context(|| format!("cannot write {}", snapshot_path.display()))?;
    vile_core::io::write_atomic(&log_path, log.as_bytes())
        .with_context(|| format!("cannot write {}", log_path.display()))?;
    writeln!(
        out,
        "Read {} at {}: {} ms, consistent: {}.",
        device.product.as_deref().unwrap_or("keyboard"),
        device.path,
        snapshot
            .ended_unix_ms
            .saturating_sub(snapshot.started_unix_ms),
        if snapshot.consistent { "yes" } else { "no" }
    )?;
    writeln!(out, "Wrote {}.", snapshot_path.display())?;
    writeln!(
        out,
        "Wrote {} (every request and reply).",
        log_path.display()
    )?;
    let exported = snapshot.export();
    if let Ok(bytes) = &exported {
        vile_core::io::write_atomic(&layout_path, bytes)
            .with_context(|| format!("cannot write {}", layout_path.display()))?;
        writeln!(out, "Wrote {}.", layout_path.display())?;
    }
    footer(out, requests)?;
    exported
        .map(|_| ())
        .map_err(|reason| anyhow!("layout.vil was not written: {reason}"))
}

fn compare_file(
    backend: &mut dyn DeviceBackend,
    file: &Path,
    path: Option<&str>,
    json: bool,
    out: &mut dyn Write,
) -> Result<()> {
    let (doc, _) = Document::load(file)?;
    if !json {
        writeln!(out, "{CLOSE_VIAL}")?;
    }
    let Outcome {
        result,
        device,
        requests,
        ..
    } = snapshot(backend, path)?;
    let snapshot = match result {
        Ok(snapshot) => snapshot,
        Err(e) => {
            footer(out, requests)?;
            return Err(e);
        }
    };
    let comparison = compare(&snapshot, &doc);
    if json {
        let value = serde_json::json!({
            "file": file.display().to_string(),
            "device": device,
            "snapshot_consistent": snapshot.consistent,
            "equal": comparison.equal(),
            "comparison": comparison,
            "requests": requests,
        });
        serde_json::to_writer_pretty(&mut *out, &value)?;
        writeln!(out)?;
        return Ok(());
    }
    writeln!(
        out,
        "Comparing {} with {} at {}; changes read file -> keyboard.",
        file.display(),
        device.product.as_deref().unwrap_or("keyboard"),
        device.path
    )?;
    if !snapshot.consistent {
        writeln!(
            out,
            "The keyboard changed between the two reads; those domains are unreadable."
        )?;
    }
    print_comparison(&comparison, out)?;
    footer(out, requests)
}

fn domain_name(domain: &vile_device::Domain) -> String {
    serde_json::to_value(domain)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_else(|| format!("{domain:?}"))
}

fn print_comparison(comparison: &Comparison, out: &mut dyn Write) -> Result<()> {
    for line in &comparison.meta {
        writeln!(out, "meta: {line}")?;
    }
    for (domain, result) in &comparison.domains {
        let name = domain_name(domain);
        match result {
            DomainComparison::Equal => writeln!(out, "{name:<16} equal")?,
            DomainComparison::Different { changes } => {
                writeln!(out, "{name:<16} different ({})", changes.len())?;
                for change in changes {
                    writeln!(out, "    {change}")?;
                }
            }
            DomainComparison::UnsupportedByDevice { file_entries } => writeln!(
                out,
                "{name:<16} unsupported by the keyboard ({file_entries} in the file)"
            )?,
            DomainComparison::AbsentInFile => writeln!(out, "{name:<16} absent in the file")?,
            DomainComparison::Unreadable { reason } => {
                writeln!(out, "{name:<16} unreadable: {reason}")?;
            }
        }
    }
    for mismatch in &comparison.capacity {
        writeln!(
            out,
            "capacity: {} file {} keyboard {}",
            mismatch.what, mismatch.file, mismatch.device
        )?;
    }
    for intent in &comparison.intents {
        writeln!(out, "intent: {intent}")?;
    }
    writeln!(
        out,
        "Result: {}",
        if comparison.equal() {
            "equal"
        } else {
            "different"
        }
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use vile_device::protocol::ReadRequest;
    use vile_sim::{Change, Fault, Profile, SharedKeyboard, SimBackend, SimKeyboard, shared};

    fn fixture(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures")
            .join(name)
    }

    fn owner() -> SharedKeyboard {
        let (doc, _) = Document::load(&fixture("corne.vil")).unwrap();
        shared(SimKeyboard::from_document(Profile::named("corne-owner"), &doc).unwrap())
    }

    fn run_text(op: DeviceCommand, backend: &mut SimBackend) -> (Result<()>, String) {
        let mut out = Vec::new();
        let result = run(op, backend, &mut out);
        (result, String::from_utf8(out).unwrap())
    }

    fn total_requests(keyboards: &[&SharedKeyboard]) -> usize {
        keyboards
            .iter()
            .map(|k| k.lock().unwrap().log().len())
            .sum()
    }

    #[test]
    fn list_prints_every_keyboard_and_the_request_count() {
        let (a, b) = (owner(), owner());
        let mut backend = SimBackend::new();
        backend.add(a.clone());
        backend.add(b.clone());
        let (result, text) = run_text(DeviceCommand::List { json: false }, &mut backend);
        result.unwrap();
        assert!(text.contains("sim:0  4653:0004  Corne v4  uid 5010774632021243529"));
        assert!(text.contains("sim:1"));
        assert!(text.contains("2 request(s) sent, all reads; no write was sent"));
        assert_eq!(total_requests(&[&a, &b]), 2);
    }

    #[test]
    fn read_writes_the_snapshot_and_the_layout() {
        let keyboard = owner();
        let mut backend = SimBackend::new();
        backend.add(keyboard.clone());
        let dir = tempfile::tempdir().unwrap();
        let output = dir.path().join("read1");
        let (result, text) = run_text(
            DeviceCommand::Read {
                path: None,
                output: output.clone(),
            },
            &mut backend,
        );
        result.unwrap();
        assert_eq!(
            std::fs::read(output.join("layout.vil")).unwrap(),
            std::fs::read(fixture("corne.vil")).unwrap()
        );
        let snapshot: serde_json::Value =
            serde_json::from_slice(&std::fs::read(output.join("snapshot.json")).unwrap()).unwrap();
        assert_eq!(snapshot["consistent"], true);
        assert!(text.starts_with(CLOSE_VIAL));
        let sent = total_requests(&[&keyboard]);
        // The log holds every request of the read (the listing request is
        // not part of it), each a read with its reply.
        let log = std::fs::read_to_string(output.join("exchanges.txt")).unwrap();
        assert_eq!(log.lines().count(), sent - 1);
        for line in log.lines() {
            let payload = vile_device::parse_hex32(line.split(' ').next().unwrap()).unwrap();
            assert!(vile_device::protocol::is_read_payload(&payload), "{line}");
            assert!(vile_device::parse_hex32(line.split(' ').nth(1).unwrap()).is_some());
        }
        assert!(text.contains(&format!("{sent} request(s) sent, all reads; no write")));
        // A second read into the same directory keeps the first.
        let (result, _) = run_text(
            DeviceCommand::Read {
                path: None,
                output: output.clone(),
            },
            &mut backend,
        );
        assert!(result.unwrap_err().to_string().contains("exists"));
    }

    #[test]
    fn read_needs_a_path_when_several_keyboards_are_connected() {
        let (a, b) = (owner(), owner());
        let mut backend = SimBackend::new();
        backend.add(a.clone());
        backend.add(b.clone());
        let dir = tempfile::tempdir().unwrap();
        let output = dir.path().join("read");
        let (result, _) = run_text(
            DeviceCommand::Read {
                path: None,
                output: output.clone(),
            },
            &mut backend,
        );
        assert!(result.unwrap_err().to_string().contains("--path"));
        assert!(!output.exists());
        for keyboard in [&a, &b] {
            let kb = keyboard.lock().unwrap();
            assert!(
                kb.log()
                    .iter()
                    .all(|p| *p == ReadRequest::Identify.payload())
            );
        }
        let (result, _) = run_text(
            DeviceCommand::Read {
                path: Some("sim:1".into()),
                output: output.clone(),
            },
            &mut backend,
        );
        result.unwrap();
        assert!(output.join("layout.vil").exists());
    }

    #[test]
    fn an_inconsistent_read_keeps_the_snapshot_and_withholds_the_layout() {
        // Find where the second pass starts: the fourth keyboard-id request
        // (one for the listing, two in the probe).
        let clean = owner();
        let mut backend = SimBackend::new();
        backend.add(clean.clone());
        let dir = tempfile::tempdir().unwrap();
        let read = DeviceCommand::Read {
            path: None,
            output: dir.path().join("clean"),
        };
        run_text(read, &mut backend).0.unwrap();
        let at = 2 + clean
            .lock()
            .unwrap()
            .log()
            .iter()
            .enumerate()
            .filter(|(_, p)| **p == ReadRequest::Identify.payload())
            .nth(3)
            .unwrap()
            .0;
        let keyboard = owner();
        keyboard.lock().unwrap().add_fault(Fault::ConcurrentWrite {
            at,
            change: Change::MacroByte {
                offset: 2,
                value: 0x35,
            },
        });
        let mut backend = SimBackend::new();
        backend.add(keyboard);
        let dir = tempfile::tempdir().unwrap();
        let (result, text) = run_text(
            DeviceCommand::Read {
                path: None,
                output: dir.path().to_path_buf(),
            },
            &mut backend,
        );
        let error = result.unwrap_err().to_string();
        assert!(error.contains("layout.vil was not written"), "{error}");
        assert!(text.contains("consistent: no"));
        assert!(dir.path().join("snapshot.json").exists());
        assert!(!dir.path().join("layout.vil").exists());
    }

    #[test]
    fn a_failed_read_still_reports_its_requests() {
        let keyboard = owner();
        keyboard
            .lock()
            .unwrap()
            .add_fault(Fault::DisconnectAt { at: 30 });
        let mut backend = SimBackend::new();
        backend.add(keyboard);
        let dir = tempfile::tempdir().unwrap();
        let (result, text) = run_text(
            DeviceCommand::Read {
                path: None,
                output: dir.path().join("read"),
            },
            &mut backend,
        );
        assert!(result.unwrap_err().to_string().contains("disconnected"));
        assert!(
            text.contains("30 request(s) sent, all reads; no write"),
            "{text}"
        );
        assert!(!dir.path().join("read").exists());
    }

    #[test]
    fn compare_reports_equal_and_different_domains() {
        let mut backend = SimBackend::new();
        backend.add(owner());
        let (result, text) = run_text(
            DeviceCommand::Compare {
                file: fixture("corne.vil"),
                path: None,
                json: false,
            },
            &mut backend,
        );
        result.unwrap();
        assert!(text.contains("keymap           equal"), "{text}");
        assert!(text.contains("Result: equal"));
        assert!(text.contains("no write was sent"));

        let keyboard = owner();
        keyboard.lock().unwrap().set_keycode(0, 0, 1, 0x000f);
        let mut backend = SimBackend::new();
        backend.add(keyboard);
        let (result, text) = run_text(
            DeviceCommand::Compare {
                file: fixture("corne.vil"),
                path: None,
                json: true,
            },
            &mut backend,
        );
        result.unwrap();
        let json: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(json["equal"], false);
        assert_eq!(
            json["comparison"]["domains"]["keymap"]["changes"][0],
            "L0 r0c1: KC_B -> KC_L"
        );
    }
}
