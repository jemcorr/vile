//! The unlock flow under transport faults, on the simulator: a failure at
//! or after the poll that unlocks must still let `lock` relock the
//! keyboard. Requests are numbered from 1: the status (1), the start (2),
//! polls 3-52 (the 50th unlocks), the status after it (53); then `lock`
//! sends a status (54), the lock (55) and a status (56).
use vile_core::Document;
use vile_device::unlock::{self, TIMEOUT, UnlockError};
use vile_sim::{Fault, Profile, SharedKeyboard, SimKeyboard, SimTransport, shared};

fn held(fault: Option<Fault>) -> (SharedKeyboard, SimTransport) {
    let path = format!(
        "{}/../../tests/fixtures/corne.vil",
        env!("CARGO_MANIFEST_DIR")
    );
    let doc = Document::from_vil_bytes(&std::fs::read(path).unwrap())
        .unwrap()
        .0;
    let mut kb = SimKeyboard::from_document(Profile::named("corne-owner"), &doc).unwrap();
    kb.hold_unlock_keys(true);
    if let Some(fault) = fault {
        kb.add_fault(fault);
    }
    let kb = shared(kb);
    (kb.clone(), SimTransport::new(kb))
}

fn flags(kb: &SharedKeyboard) -> (bool, bool) {
    let kb = kb.lock().unwrap();
    (kb.state().unlocked, kb.state().unlock_in_progress)
}

#[test]
fn a_lost_reply_at_or_after_the_unlocking_poll_still_relocks() {
    for fault in [
        Fault::DropReply { at: 52 },
        Fault::Garble { at: 52, seed: 7 },
        Fault::DropReply { at: 53 },
        Fault::Garble { at: 53, seed: 7 },
    ] {
        let (kb, mut t) = held(Some(fault.clone()));
        let result = unlock::unlock(&mut t, TIMEOUT, &mut |_| {});
        assert!(result.is_err(), "{fault:?}");
        // The firmware unlocked although vile saw an error.
        assert_eq!(flags(&kb), (true, false), "{fault:?}");
        assert_eq!(unlock::lock(&mut t), Ok(()), "{fault:?}");
        assert_eq!(flags(&kb), (false, false), "{fault:?}");
    }
}

#[test]
fn a_failed_status_read_does_not_stop_the_lock() {
    let (kb, mut t) = held(Some(Fault::DropReply { at: 54 }));
    assert!(unlock::unlock(&mut t, TIMEOUT, &mut |_| {}).is_ok());
    assert_eq!(flags(&kb), (true, false));
    assert_eq!(unlock::lock(&mut t), Ok(()));
    assert_eq!(flags(&kb), (false, false));
}

#[test]
fn a_disconnect_at_the_unlocking_poll_reports_the_lock_failure() {
    let (kb, mut t) = held(Some(Fault::DisconnectAt { at: 52 }));
    assert!(matches!(
        unlock::unlock(&mut t, TIMEOUT, &mut |_| {}),
        Err(UnlockError::Transport(_))
    ));
    // The packet never reached the firmware: still in progress, locked.
    assert_eq!(flags(&kb), (false, true));
    assert!(matches!(
        unlock::lock(&mut t),
        Err(UnlockError::Transport(_))
    ));
}
