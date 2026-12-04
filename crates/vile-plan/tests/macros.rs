//! The macro buffer rewrite: chunk steps, the one-packet guard, capacity
//! boundaries and the classification of an interrupted write.
mod support;
use std::collections::BTreeMap;
use support::*;
use vile_core::{Document, MacroAction};
use vile_plan::macros::{MacroBuffer, MacroStep, WRITING, chunk_steps, classify, step};
use vile_plan::{Field, PlanError, Staged, Value, plan};

const SIZE: usize = 1583;

fn buffer(fill: &[(usize, u8)]) -> Vec<u8> {
    let mut b = vec![0; SIZE];
    for &(i, v) in fill {
        b[i] = v;
    }
    b
}

/// Replays `steps` from `from` and checks each is one packet.
fn replay(from: &[u8], steps: &[(Vec<u8>, Vec<u8>)]) -> Vec<u8> {
    let mut now = from.to_vec();
    for (a, b) in steps {
        assert_eq!(*a, now, "each step starts where the last ended");
        step(a, b, SIZE).expect("one packet");
        now = b.clone();
    }
    now
}

#[test]
fn equal_buffers_need_no_step() {
    let b = buffer(&[(0, b'a')]);
    assert!(chunk_steps(&b, &b).is_empty());
}

#[test]
fn a_body_change_turns_macros_off_writes_and_turns_them_on() {
    let from = buffer(&[(0, b'a')]);
    let to = buffer(&[(0, b'b'), (100, b'c')]);
    let steps = chunk_steps(&from, &to);
    // Off, window 0-27, window 84-111, on.
    assert_eq!(steps.len(), 4);
    assert_eq!(
        step(&steps[0].0, &steps[0].1, SIZE),
        Ok(MacroStep::Validity {
            from: 0,
            to: WRITING
        })
    );
    assert_eq!(
        step(&steps[1].0, &steps[1].1, SIZE),
        Ok(MacroStep::Bytes {
            offset: 0,
            bytes: vec![b'b']
        })
    );
    assert_eq!(
        step(&steps[2].0, &steps[2].1, SIZE),
        Ok(MacroStep::Bytes {
            offset: 100,
            bytes: vec![b'c']
        })
    );
    assert_eq!(
        step(&steps[3].0, &steps[3].1, SIZE),
        Ok(MacroStep::Validity {
            from: WRITING,
            to: 0
        })
    );
    // Every byte but the last is written with the validity byte nonzero.
    for (a, b) in &steps[1..3] {
        assert_ne!(a[SIZE - 1], 0);
        assert_ne!(b[SIZE - 1], 0);
    }
    assert_eq!(replay(&from, &steps), to);
}

#[test]
fn a_whole_buffer_rewrite_takes_every_window() {
    let from = vec![0; SIZE];
    let mut to = vec![b'x'; SIZE];
    to[SIZE - 1] = 0;
    let steps = chunk_steps(&from, &to);
    // 1582 body bytes: 56 windows of 28 and one of 14, plus off and on.
    assert_eq!(steps.len(), 57 + 2);
    assert_eq!(replay(&from, &steps), to);
}

#[test]
fn a_buffer_already_off_is_written_without_turning_it_off_again() {
    // A restore from an interrupted write: the validity byte is 0xff.
    let from = buffer(&[(5, b'q'), (SIZE - 1, WRITING)]);
    let to = buffer(&[(5, b'r')]);
    let steps = chunk_steps(&from, &to);
    assert_eq!(steps.len(), 2);
    assert_eq!(replay(&from, &steps), to);
    // A backup whose own validity byte was nonzero is restored as it was.
    let to = buffer(&[(5, b'r'), (SIZE - 1, 0x07)]);
    let steps = chunk_steps(&from, &to);
    assert_eq!(replay(&from, &steps), to);
}

#[test]
fn a_step_is_one_packet_and_never_writes_the_body_with_macros_on() {
    let from = buffer(&[]);
    // Body bytes with the validity byte 0.
    let to = buffer(&[(3, 1)]);
    assert!(
        step(&from, &to, SIZE)
            .unwrap_err()
            .contains("validity byte is nonzero")
    );
    // Body bytes and the validity byte in one step.
    let to = buffer(&[(SIZE - 2, 1), (SIZE - 1, WRITING)]);
    assert!(
        step(&from, &to, SIZE)
            .unwrap_err()
            .contains("not in the step")
    );
    // More than 28 bytes apart.
    let off = buffer(&[(SIZE - 1, WRITING)]);
    let to = buffer(&[(0, 1), (28, 1), (SIZE - 1, WRITING)]);
    assert!(step(&off, &to, SIZE).unwrap_err().contains("at most 28"));
    let to = buffer(&[(0, 1), (27, 1), (SIZE - 1, WRITING)]);
    assert_eq!(
        step(&off, &to, SIZE).map(|s| s.describe()),
        Ok("bytes 0-27 (28 bytes)".into())
    );
    // Another size, or nothing.
    assert!(step(&from[1..], &to[1..], SIZE).is_err());
    assert!(step(&from, &from, SIZE).unwrap_err().contains("nothing"));
}

#[test]
fn an_interrupted_write_is_classified_by_window() {
    let before = buffer(&[(0, b'a'), (30, b'b'), (60, b'c')]);
    let intended = buffer(&[(0, b'x'), (30, b'y'), (60, b'z')]);
    let steps = chunk_steps(&before, &intended);
    assert_eq!(classify(&before, &intended, &before), MacroBuffer::Backup);
    assert_eq!(
        classify(&before, &intended, &intended),
        MacroBuffer::Intended
    );
    // After off and the first window.
    assert_eq!(
        classify(&before, &intended, &steps[1].1),
        MacroBuffer::Interrupted {
            written: 1,
            pending: 2,
            other: 0,
            validity: WRITING
        }
    );
    // After every window, before the validity byte is cleared.
    let last_body = &steps[steps.len() - 2].1;
    assert_eq!(
        classify(&before, &intended, last_body),
        MacroBuffer::Interrupted {
            written: 3,
            pending: 0,
            other: 0,
            validity: WRITING
        }
    );
    // A window holding neither, and a window the plan left alone.
    let mut odd = steps[1].1.clone();
    odd[31] = b'!';
    odd[1000] = b'?';
    assert_eq!(
        classify(&before, &intended, &odd),
        MacroBuffer::Interrupted {
            written: 1,
            pending: 1,
            other: 2,
            validity: WRITING
        }
    );
    assert!(
        classify(&before, &intended, &odd)
            .describe()
            .contains("no macro plays")
    );
    assert_eq!(
        classify(&before, &intended, &odd[1..]),
        MacroBuffer::Unknown
    );
}

/// `n` bytes of macros, NUL terminators included, in macro 0.
fn with_macro_bytes(doc: &Document, n: usize) -> Document {
    let mut d = doc.clone();
    for m in &mut d.macros {
        m.actions.clear();
    }
    // 16 macros, 16 terminators; macro 0 carries the rest as text.
    let text = n - d.macros.len();
    if text > 0 {
        d.macros[0].actions = vec![MacroAction::Text("m".repeat(text))];
    }
    d
}

#[test]
fn capacity_is_enforced_before_any_write() {
    let doc = fixture();
    let snap = snapshot(keyboard(&doc));
    let none = BTreeMap::new();
    // 0 bytes of content: every macro empty, 16 terminators.
    let empty = with_macro_bytes(&doc, 16);
    let p = plan(&snap, Staged::Document(&empty), &snap, &none).unwrap();
    assert!(p.steps.iter().any(|s| s.op.field == Field::Macros));
    // capacity - 1 bytes: the most that fits beside the validity byte.
    let full = with_macro_bytes(&doc, SIZE - 1);
    let p = plan(&snap, Staged::Document(&full), &snap, &none).unwrap();
    let last = p
        .steps
        .iter()
        .rev()
        .find(|s| s.op.field == Field::Macros)
        .unwrap();
    let Value::Bytes(final_bytes) = &last.op.to else {
        panic!()
    };
    assert_eq!(final_bytes.len(), SIZE);
    assert_eq!(final_bytes[SIZE - 1], 0);
    // capacity bytes: refused, nothing planned.
    let over = with_macro_bytes(&doc, SIZE);
    let Err(PlanError::Staged(r)) = plan(&snap, Staged::Document(&over), &snap, &none) else {
        panic!("planned an overflow");
    };
    assert!(r[0].reason.contains("the macros need 1583 bytes"), "{r:?}");
}
