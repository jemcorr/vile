//! Linux test helper: exposes a `SimKeyboard` as a real HID device through
//! `/dev/uhid`, so hidapi, hidraw and udev are exercised end to end. It is
//! for CI only and needs write access to `/dev/uhid`.
//!
//! Usage: `vile-uhid PROFILE [FILE.vil] [--disconnect-at N]`
//!
//! It prints `created` once the device exists, answers each output report
//! with the simulator's reply, and destroys the device when the simulator
//! disconnects or on end of input. Commands outside the read set make the
//! simulator panic, which ends the helper and fails the job.
use std::fs::OpenOptions;
use std::io::{Read, Write};
use std::process::ExitCode;

use vile_core::Document;
use vile_device::TransportError;
use vile_device::backend::SERIAL_MARKER;
use vile_sim::uhid::{self, Event};
use vile_sim::{Fault, Profile, SimKeyboard};

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("vile-uhid: {e}");
            ExitCode::from(1)
        }
    }
}

fn run() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let mut profile = None;
    let mut file = None;
    let mut disconnect_at = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--disconnect-at" => {
                let n = args.next().ok_or("--disconnect-at needs a number")?;
                disconnect_at = Some(n.parse::<usize>().map_err(|e| e.to_string())?);
            }
            _ if profile.is_none() => profile = Some(arg),
            _ if file.is_none() => file = Some(arg),
            _ => return Err(format!("unexpected argument {arg}")),
        }
    }
    let name = profile.ok_or("usage: vile-uhid PROFILE [FILE.vil] [--disconnect-at N]")?;
    if !Profile::names().contains(&name.as_str()) {
        return Err(format!("unknown profile {name}"));
    }
    let profile = Profile::named(&name);
    let definition: serde_json::Value =
        serde_json::from_slice(&profile.definition).map_err(|e| e.to_string())?;
    let mut keyboard = match file {
        Some(path) => {
            let (doc, _) =
                Document::load(std::path::Path::new(&path)).map_err(|e| e.to_string())?;
            SimKeyboard::from_document(profile, &doc)?
        }
        None => SimKeyboard::blank(profile),
    };
    if let Some(at) = disconnect_at {
        keyboard.add_fault(Fault::DisconnectAt { at });
    }
    let id = |key: &str| {
        definition
            .get(key)
            .and_then(serde_json::Value::as_str)
            .and_then(|s| u32::from_str_radix(s.trim_start_matches("0x"), 16).ok())
            .unwrap_or(0)
    };
    let mut dev = OpenOptions::new()
        .read(true)
        .write(true)
        .open("/dev/uhid")
        .map_err(|e| format!("cannot open /dev/uhid: {e}"))?;
    let product = definition
        .get("name")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("vile simulator");
    write(
        &mut dev,
        &uhid::create2(&uhid::Create {
            name: product,
            phys: "vile-uhid",
            uniq: SERIAL_MARKER,
            bus: uhid::BUS_USB,
            vendor: id("vendorId"),
            product: id("productId"),
            version: 1,
            descriptor: uhid::VIAL_REPORT_DESCRIPTOR,
        }),
    )?;
    println!("created");
    std::io::stdout().flush().map_err(|e| e.to_string())?;
    let mut buffer = vec![0; uhid::EVENT_SIZE];
    loop {
        let n = dev.read(&mut buffer).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        let (data, reply) = match uhid::parse(&buffer[..n]) {
            Some(Event::Output { data }) => (data, None),
            Some(Event::SetReport { id, data }) => (data, Some(id)),
            Some(Event::GetReport { id }) => {
                // EIO: the firmware has no feature or input reports to get.
                write(&mut dev, &uhid::get_report_reply(id, 5))?;
                continue;
            }
            _ => continue,
        };
        if let Some(id) = reply {
            write(&mut dev, &uhid::set_report_reply(id, 0))?;
        }
        let Some(payload) = uhid::payload(&data) else {
            eprintln!("vile-uhid: ignoring a {}-byte report", data.len());
            continue;
        };
        match keyboard.exchange(payload) {
            Ok(reply) => write(&mut dev, &uhid::input2(&reply))?,
            Err(TransportError::Disconnected) => {
                eprintln!("vile-uhid: disconnecting as asked");
                break;
            }
            // A dropped reply: send nothing, the reader times out.
            Err(_) => {}
        }
    }
    write(&mut dev, &uhid::destroy())?;
    Ok(())
}

fn write(dev: &mut std::fs::File, event: &[u8]) -> Result<(), String> {
    dev.write_all(event)
        .map_err(|e| format!("uhid write failed: {e}"))
}
