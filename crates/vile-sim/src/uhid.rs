//! Raw Linux `uhid` events, encoded by hand so the helper needs no bindings
//! and no unsafe code. Layouts follow `include/uapi/linux/uhid.h` (every
//! struct packed; `UHID_DATA_MAX` and `HID_MAX_DESCRIPTOR_SIZE` are 4096) and
//! `drivers/hid/uhid.c` in mainline Linux. The codec builds on every OS; only
//! the helper binary opens `/dev/uhid`.

pub const DESTROY: u32 = 1;
pub const START: u32 = 2;
pub const STOP: u32 = 3;
pub const OPEN: u32 = 4;
pub const CLOSE: u32 = 5;
pub const OUTPUT: u32 = 6;
pub const GET_REPORT: u32 = 9;
pub const GET_REPORT_REPLY: u32 = 10;
pub const CREATE2: u32 = 11;
pub const INPUT2: u32 = 12;
pub const SET_REPORT: u32 = 13;
pub const SET_REPORT_REPLY: u32 = 14;

pub const DATA_MAX: usize = 4096;
/// `sizeof(struct uhid_event)`: the type and the largest union member,
/// `uhid_create2_req` (128 + 64 + 64 + 2 + 2 + 4 * 4 + 4096 bytes).
pub const EVENT_SIZE: usize = 4 + 4372;

pub const BUS_USB: u16 = 0x03;

/// QMK's raw HID report descriptor: usage page 0xFF60, usage 0x61, one
/// 32-byte input report (usage 0x62) and one 32-byte output report (usage
/// 0x63), no report IDs. Vial matches the usage page and usage.
pub const VIAL_REPORT_DESCRIPTOR: &[u8] = &[
    0x06, 0x60, 0xff, // Usage Page (0xFF60)
    0x09, 0x61, // Usage (0x61)
    0xa1, 0x01, // Collection (Application)
    0x09, 0x62, //   Usage (0x62)
    0x15, 0x00, //   Logical Minimum (0)
    0x26, 0xff, 0x00, //   Logical Maximum (255)
    0x95, 0x20, //   Report Count (32)
    0x75, 0x08, //   Report Size (8)
    0x81, 0x02, //   Input (Data, Variable, Absolute)
    0x09, 0x63, //   Usage (0x63)
    0x15, 0x00, //   Logical Minimum (0)
    0x26, 0xff, 0x00, //   Logical Maximum (255)
    0x95, 0x20, //   Report Count (32)
    0x75, 0x08, //   Report Size (8)
    0x91, 0x02, //   Output (Data, Variable, Absolute)
    0xc0, // End Collection
];

fn event(kind: u32) -> Vec<u8> {
    let mut out = vec![0; EVENT_SIZE];
    out[..4].copy_from_slice(&kind.to_ne_bytes());
    out
}

fn put_str(out: &mut [u8], text: &str) {
    // NUL-terminated; truncated to fit.
    let bytes = text.as_bytes();
    let n = bytes.len().min(out.len() - 1);
    out[..n].copy_from_slice(&bytes[..n]);
}

pub struct Create<'a> {
    pub name: &'a str,
    pub phys: &'a str,
    pub uniq: &'a str,
    pub bus: u16,
    pub vendor: u32,
    pub product: u32,
    pub version: u32,
    pub descriptor: &'a [u8],
}

/// `UHID_CREATE2`. Offsets within the event: name 4, phys 132, uniq 196,
/// rd_size 260, bus 262, vendor 264, product 268, version 272, country 276,
/// rd_data 280.
pub fn create2(c: &Create<'_>) -> Vec<u8> {
    assert!(c.descriptor.len() <= DATA_MAX);
    let mut out = event(CREATE2);
    put_str(&mut out[4..132], c.name);
    put_str(&mut out[132..196], c.phys);
    put_str(&mut out[196..260], c.uniq);
    out[260..262].copy_from_slice(&(c.descriptor.len() as u16).to_ne_bytes());
    out[262..264].copy_from_slice(&c.bus.to_ne_bytes());
    out[264..268].copy_from_slice(&c.vendor.to_ne_bytes());
    out[268..272].copy_from_slice(&c.product.to_ne_bytes());
    out[272..276].copy_from_slice(&c.version.to_ne_bytes());
    out[280..280 + c.descriptor.len()].copy_from_slice(c.descriptor);
    out
}

/// `UHID_INPUT2`: size at 4, data at 6.
pub fn input2(data: &[u8]) -> Vec<u8> {
    assert!(data.len() <= DATA_MAX);
    let mut out = event(INPUT2);
    out[4..6].copy_from_slice(&(data.len() as u16).to_ne_bytes());
    out[6..6 + data.len()].copy_from_slice(data);
    out
}

pub fn destroy() -> Vec<u8> {
    event(DESTROY)
}

/// `UHID_SET_REPORT_REPLY`: id at 4, err at 8.
pub fn set_report_reply(id: u32, err: u16) -> Vec<u8> {
    let mut out = event(SET_REPORT_REPLY);
    out[4..8].copy_from_slice(&id.to_ne_bytes());
    out[8..10].copy_from_slice(&err.to_ne_bytes());
    out
}

/// `UHID_GET_REPORT_REPLY` with an error and no data: id at 4, err at 8,
/// size at 10.
pub fn get_report_reply(id: u32, err: u16) -> Vec<u8> {
    let mut out = event(GET_REPORT_REPLY);
    out[4..8].copy_from_slice(&id.to_ne_bytes());
    out[8..10].copy_from_slice(&err.to_ne_bytes());
    out
}

/// An event read from `/dev/uhid`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Start,
    Stop,
    Open,
    Close,
    /// `uhid_output_req`: data at 4 (4096 bytes), size at 4100, rtype at 4102.
    Output {
        data: Vec<u8>,
    },
    /// `uhid_get_report_req`: id at 4.
    GetReport {
        id: u32,
    },
    /// `uhid_set_report_req`: id at 4, rnum 8, rtype 9, size 10, data 12.
    SetReport {
        id: u32,
        data: Vec<u8>,
    },
    Other(u32),
}

fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_ne_bytes(bytes.get(at..at + 2)?.try_into().ok()?))
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_ne_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

/// Parses one event; `None` when it is too short for its type.
pub fn parse(bytes: &[u8]) -> Option<Event> {
    Some(match u32_at(bytes, 0)? {
        START => Event::Start,
        STOP => Event::Stop,
        OPEN => Event::Open,
        CLOSE => Event::Close,
        OUTPUT => {
            let size = usize::from(u16_at(bytes, 4 + DATA_MAX)?).min(DATA_MAX);
            Event::Output {
                data: bytes.get(4..4 + size)?.to_vec(),
            }
        }
        GET_REPORT => Event::GetReport {
            id: u32_at(bytes, 4)?,
        },
        SET_REPORT => {
            let size = usize::from(u16_at(bytes, 10)?).min(DATA_MAX);
            Event::SetReport {
                id: u32_at(bytes, 4)?,
                data: bytes.get(12..12 + size)?.to_vec(),
            }
        }
        other => Event::Other(other),
    })
}

/// The 32-byte VIA payload of an output report. hidraw may pass the report
/// number 0 in front of an unnumbered report; both forms are accepted.
pub fn payload(data: &[u8]) -> Option<[u8; 32]> {
    match data.len() {
        32 => data.try_into().ok(),
        33 if data[0] == 0 => data[1..].try_into().ok(),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn create2_places_every_field_at_its_kernel_offset() {
        let e = create2(&Create {
            name: "Corne v4",
            phys: "vile-uhid",
            uniq: "vial:f64c2b3c",
            bus: BUS_USB,
            vendor: 0x4653,
            product: 0x0004,
            version: 1,
            descriptor: VIAL_REPORT_DESCRIPTOR,
        });
        assert_eq!(e.len(), 4376);
        assert_eq!(u32_at(&e, 0), Some(CREATE2));
        assert_eq!(&e[4..12], b"Corne v4");
        assert_eq!(e[12], 0);
        assert_eq!(&e[132..141], b"vile-uhid");
        assert_eq!(&e[196..209], b"vial:f64c2b3c");
        assert_eq!(u16_at(&e, 260), Some(VIAL_REPORT_DESCRIPTOR.len() as u16));
        assert_eq!(u16_at(&e, 262), Some(3));
        assert_eq!(u32_at(&e, 264), Some(0x4653));
        assert_eq!(u32_at(&e, 268), Some(4));
        assert_eq!(u32_at(&e, 272), Some(1));
        assert_eq!(u32_at(&e, 276), Some(0));
        assert_eq!(&e[280..283], [0x06, 0x60, 0xff]);
    }

    #[test]
    fn input2_and_replies_follow_the_kernel_layout() {
        let e = input2(&[7; 32]);
        assert_eq!(
            (e.len(), u32_at(&e, 0), u16_at(&e, 4)),
            (4376, Some(12), Some(32))
        );
        assert_eq!(e[6..38], [7; 32]);
        assert_eq!(e[38], 0);
        let e = set_report_reply(9, 0);
        assert_eq!(
            (u32_at(&e, 0), u32_at(&e, 4), u16_at(&e, 8)),
            (Some(14), Some(9), Some(0))
        );
        let e = get_report_reply(5, 5);
        assert_eq!(
            (u32_at(&e, 0), u32_at(&e, 4), u16_at(&e, 8)),
            (Some(10), Some(5), Some(5))
        );
        assert_eq!(u32_at(&destroy(), 0), Some(1));
    }

    #[test]
    fn output_and_set_report_events_parse() {
        let mut e = vec![0; EVENT_SIZE];
        e[..4].copy_from_slice(&OUTPUT.to_ne_bytes());
        e[4] = 0;
        e[5] = 0x11;
        e[4 + DATA_MAX..4 + DATA_MAX + 2].copy_from_slice(&33u16.to_ne_bytes());
        let Some(Event::Output { data }) = parse(&e) else {
            panic!("not an output event");
        };
        assert_eq!(data.len(), 33);
        assert_eq!(payload(&data).unwrap()[0], 0x11);

        let mut e = vec![0; EVENT_SIZE];
        e[..4].copy_from_slice(&SET_REPORT.to_ne_bytes());
        e[4..8].copy_from_slice(&42u32.to_ne_bytes());
        e[10..12].copy_from_slice(&32u16.to_ne_bytes());
        e[12] = 0xfe;
        let Some(Event::SetReport { id, data }) = parse(&e) else {
            panic!("not a set-report event");
        };
        assert_eq!((id, data.len(), payload(&data).unwrap()[0]), (42, 32, 0xfe));
        assert_eq!(parse(&START.to_ne_bytes()), Some(Event::Start));
        assert_eq!(parse(&[1, 0]), None);
        assert_eq!(payload(&[1; 33]), None);
    }
}
