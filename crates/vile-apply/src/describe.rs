//! Review text: stored values and unlock keys as people read them.
use vile_core::{Catalog, Document, Keycode, Slot};
use vile_plan::{Field, MacroStep, Operation, Value};

/// The unlock keys as `r0c0 (KC_TAB on layer 0)`: matrix position and
/// layer-0 keycode.
pub fn key_label(doc: &Document, (r, c): (u8, u8)) -> String {
    let code = doc
        .layout
        .first()
        .and_then(|l| l.get(usize::from(r)))
        .and_then(|row| row.get(usize::from(c)));
    match code {
        Some(Slot::Key(k)) => format!("r{r}c{c} ({} on layer 0)", doc.catalog().wire_name(*k)),
        _ => format!("r{r}c{c}"),
    }
}

/// Every key of `keys`, joined with "and".
pub fn keys_text(doc: &Document, keys: &[(u8, u8)]) -> String {
    let names: Vec<String> = keys.iter().map(|&k| key_label(doc, k)).collect();
    names.join(" and ")
}

/// A stored value as review text: keycodes by their Vial names, entries
/// field by field, settings as numbers.
pub fn value(catalog: &Catalog, field: Field, value: &Value) -> String {
    let name = |w: &[u8], i: usize| {
        catalog
            .wire_name(Keycode(u16::from_le_bytes([w[i * 2], w[i * 2 + 1]])))
            .to_string()
    };
    let word = |w: &[u8], i: usize| u16::from_le_bytes([w[i * 2], w[i * 2 + 1]]);
    match (field, value) {
        (_, Value::Keycode(code)) => catalog.wire_name(Keycode(*code)).to_string(),
        (Field::Combo { .. }, Value::Bytes(b)) if b.len() == 10 => {
            let inputs: Vec<String> = (0..4)
                .filter(|&i| word(b, i) != 0)
                .map(|i| name(b, i))
                .collect();
            format!("[{}] -> {}", inputs.join(" + "), name(b, 4))
        }
        (Field::TapDance { .. }, Value::Bytes(b)) if b.len() == 10 => format!(
            "tap {}, hold {}, double tap {}, tap-hold {}, term {} ms",
            name(b, 0),
            name(b, 1),
            name(b, 2),
            name(b, 3),
            word(b, 4)
        ),
        (Field::KeyOverride { .. }, Value::Bytes(b)) if b.len() == 10 => format!(
            "{} -> {}, layers 0x{:04x}, trigger mods 0x{:02x}, negative 0x{:02x}, suppressed 0x{:02x}, options 0x{:02x}",
            name(b, 0),
            name(b, 1),
            word(b, 2),
            b[6],
            b[7],
            b[8],
            b[9]
        ),
        (Field::AltRepeatKey { .. }, Value::Bytes(b)) if b.len() == 6 => format!(
            "{} -> {}, mods 0x{:02x}, options 0x{:02x}",
            name(b, 0),
            name(b, 1),
            b[4],
            b[5]
        ),
        (Field::Setting { .. }, Value::Bytes(b)) if b.len() <= 4 => {
            let mut v = [0; 4];
            v[..b.len()].copy_from_slice(b);
            u32::from_le_bytes(v).to_string()
        }
        (field, value) => vile_plan::show(field, value),
    }
}

/// One step as review text, `(from, to)`. A macro buffer step names the
/// bytes it writes or the validity byte, never macro content.
pub fn change(catalog: &Catalog, op: &Operation) -> (String, String) {
    if let (Field::Macros, Value::Bytes(a), Value::Bytes(b)) = (op.field, &op.from, &op.to) {
        return match vile_plan::macros::step(a, b, a.len()) {
            Ok(MacroStep::Validity { from, to }) => (
                format!("validity byte 0x{from:02x}"),
                format!(
                    "0x{to:02x}{}",
                    match to {
                        0 => " (macros play)",
                        _ => " (no macro plays)",
                    }
                ),
            ),
            Ok(MacroStep::Bytes { offset, bytes }) => (
                format!("bytes {offset}-{}", offset + bytes.len() - 1),
                format!("{} new bytes", bytes.len()),
            ),
            Err(e) => (format!("{} bytes", a.len()), format!("not writable: {e}")),
        };
    }
    (
        value(catalog, op.field, &op.from),
        value(catalog, op.field, &op.to),
    )
}
