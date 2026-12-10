//! Simulator end-to-end harness for P4 (`GPUI_PORT_PLAN.local.md` section 7.3).
//!
//! Runs against [`vile_device::worker`] using an in-memory simulator rig behind `--features sim`:
//! - Never writes to real HID or sets `VILE_REAL_HID`.
//! - Never writes to real app data directories or real Trash.
//! - Copies fixtures to `CARGO_TARGET_TMPDIR` before mutating or saving.
#![cfg(feature = "sim")]

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::time::Duration;

use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext};
use vile_app_core::app::{AppModel, Command};
use vile_app_core::guards::WRITE_RUNNING_TEXT;
use vile_app_core::journals::{JournalDto, is_journal_name, list_journals};
use vile_app_core::registry::CommandId;
use vile_app_core::settings::Settings;
use vile_core::Document;
use vile_desktop::apply::{Notice, Writes};
use vile_desktop::menus::{self, CloseWindow};
use vile_desktop::startup::{self, PLATFORM};
use vile_desktop::views::apply_sheet::ApplyPhase;
use vile_desktop::views::journals_sheet::JournalBackend;
use vile_desktop::views::{Shell, shell, toolbar};
use vile_desktop::{Quit, Restart};
use vile_device::backend::{DeviceBackend, DeviceDescriptor, SERIAL_MARKER, identify_into};
use vile_device::protocol::ReadRequest;
use vile_device::transport::{ReadTransport, TransportError};
use vile_device::write::{ReadWrite, WriteRequest, WriteTransport};
use vile_session::Session;
use vile_sim::{Profile, SharedKeyboard, SimKeyboard, SimTransport, shared};

struct WriteGate {
    entered: (Mutex<bool>, Condvar),
    release: (Mutex<bool>, Condvar),
}

impl WriteGate {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            entered: (Mutex::new(false), Condvar::new()),
            release: (Mutex::new(false), Condvar::new()),
        })
    }

    fn wait_entered(&self) {
        let (lock, cv) = &self.entered;
        let mut g = lock.lock().unwrap_or_else(|e| e.into_inner());
        while !*g {
            g = cv.wait(g).unwrap_or_else(|e| e.into_inner());
        }
    }

    fn pause_once(&self) {
        {
            let (lock, cv) = &self.entered;
            let mut g = lock.lock().unwrap_or_else(|e| e.into_inner());
            if *g {
                return;
            }
            *g = true;
            cv.notify_all();
        }
        let (lock, cv) = &self.release;
        let mut g = lock.lock().unwrap_or_else(|e| e.into_inner());
        while !*g {
            g = cv.wait(g).unwrap_or_else(|e| e.into_inner());
        }
    }

    fn release(&self) {
        let (lock, cv) = &self.release;
        let mut g = lock.lock().unwrap_or_else(|e| e.into_inner());
        *g = true;
        cv.notify_all();
    }
}

#[derive(Default)]
struct RigState {
    devices: Vec<(String, SharedKeyboard)>,
    wait_delay: Option<Duration>,
    write_gate: Option<Arc<WriteGate>>,
}

struct RigTransport {
    inner: SimTransport,
    gate: Option<Arc<WriteGate>>,
}

impl ReadTransport for RigTransport {
    fn exchange(&mut self, request: ReadRequest) -> Result<[u8; 32], TransportError> {
        self.inner.exchange(request)
    }
}

impl WriteTransport for RigTransport {
    fn write(&mut self, request: WriteRequest) -> Result<[u8; 32], TransportError> {
        if let Some(gate) = &self.gate {
            gate.pause_once();
        }
        self.inner.write(request)
    }

    fn wait(&mut self, duration: Duration) {
        self.inner.wait(duration)
    }
}

struct TestSimBackend(Arc<Mutex<RigState>>);

fn hex_id(definition: &serde_json::Value, key: &str) -> u16 {
    definition
        .get(key)
        .and_then(serde_json::Value::as_str)
        .and_then(|s| u16::from_str_radix(s.trim_start_matches("0x"), 16).ok())
        .unwrap_or(0)
}

impl TestSimBackend {
    fn open_transport(&self, path: &str) -> Result<RigTransport, String> {
        let (kb, delay, gate) = {
            let st = self.0.lock().unwrap_or_else(|e| e.into_inner());
            let kb = st
                .devices
                .iter()
                .find(|(p, _)| p == path)
                .map(|(_, kb)| kb.clone())
                .ok_or_else(|| format!("{path} is not a connected Vial interface"))?;
            (kb, st.wait_delay, st.write_gate.clone())
        };
        let mut inner = SimTransport::new(kb);
        if let Some(delay) = delay {
            inner = inner.on_wait(Box::new(move |_, _| {
                std::thread::sleep(delay);
            }));
        }
        Ok(RigTransport { inner, gate })
    }
}

impl DeviceBackend for TestSimBackend {
    fn name(&self) -> &'static str {
        "sim"
    }

    fn list(&mut self) -> Result<Vec<DeviceDescriptor>, String> {
        let devices = self
            .0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .devices
            .clone();
        let mut out = Vec::new();
        for (index, (path, keyboard)) in devices.into_iter().enumerate() {
            let definition: serde_json::Value = {
                let kb = keyboard.lock().unwrap_or_else(|e| e.into_inner());
                serde_json::from_slice(&kb.profile().definition).unwrap_or_default()
            };
            let mut descriptor = DeviceDescriptor {
                path,
                vendor_id: hex_id(&definition, "vendorId"),
                product_id: hex_id(&definition, "productId"),
                product: definition
                    .get("name")
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_string),
                serial: Some(format!("{SERIAL_MARKER}{index}")),
                uid: None,
                vial_protocol: None,
                error: None,
                requests: 0,
            };
            identify_into(&mut SimTransport::new(keyboard), &mut descriptor);
            out.push(descriptor);
        }
        Ok(out)
    }

    fn open(&mut self, path: &str) -> Result<Box<dyn ReadTransport>, String> {
        Ok(Box::new(self.open_transport(path)?))
    }

    fn open_writer(&mut self, path: &str) -> Result<Box<dyn ReadWrite>, String> {
        Ok(Box::new(self.open_transport(path)?))
    }
}

fn rig() -> &'static Arc<Mutex<RigState>> {
    static RIG: OnceLock<Arc<Mutex<RigState>>> = OnceLock::new();
    RIG.get_or_init(|| {
        let state = Arc::new(Mutex::new(RigState::default()));
        let backend_state = state.clone();
        vile_device::worker::install(Box::new(move || {
            Ok(Box::new(TestSimBackend(backend_state.clone())))
        }))
        .expect("test sim rig installs before device worker starts");
        state
    })
}

fn lock_rig() -> MutexGuard<'static, ()> {
    static TEST_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    let guard = TEST_LOCK
        .get_or_init(|| Mutex::new(()))
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    // Trigger rig initialization while serialized.
    let _ = rig();
    guard
}

fn configure_rig(
    devices: Vec<(String, SharedKeyboard)>,
    wait_delay: Option<Duration>,
    write_gate: Option<Arc<WriteGate>>,
) {
    let mut st = rig().lock().unwrap_or_else(|e| e.into_inner());
    st.devices = devices;
    st.wait_delay = wait_delay;
    st.write_gate = write_gate;
}

fn fixture_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures")
        .join(name)
}

fn load_doc(name: &str) -> Document {
    Document::load(&fixture_path(name)).unwrap().0
}

fn make_keyboard(profile: &str, doc: Option<&Document>) -> SharedKeyboard {
    let kb = match doc {
        Some(doc) => SimKeyboard::from_document(Profile::named(profile), doc).unwrap(),
        None => SimKeyboard::blank(Profile::named(profile)),
    };
    shared(kb)
}

fn temp_dir(tag: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("e2e-sim-{tag}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn fixture_copy(tag: &str, name: &str) -> PathBuf {
    let dir = temp_dir(&format!("doc-{tag}"));
    let dst = dir.join(name);
    std::fs::copy(fixture_path(name), &dst).unwrap();
    dst
}

fn mount(
    cx: &mut TestAppContext,
    file: Option<PathBuf>,
    journals_dir: PathBuf,
    run_start: bool,
) -> (Entity<Shell>, &mut VisualTestContext) {
    cx.executor().allow_parking();
    cx.update(|cx| {
        vile_ui::text_input::bind_keys(cx);
        let (light, dark) = vile_desktop::theme::themes();
        vile_ui::theme::init(cx, light, dark, vile_ui::theme::ThemeMode::Dark);
        startup::install_guards(cx);
        let b = menus::bindings(menus::current_platform(), |_| true, cx);
        cx.bind_keys(b);
        menus::install_handlers(cx);
    });
    let (shell_entity, vcx) = cx.add_window_view(move |window, cx| {
        let mut session = Session::new();
        if let Some(path) = file {
            session.open_path(&path).unwrap();
        }
        let model = AppModel::with_session(session, PLATFORM, Settings::default());
        let mut s = Shell::new(model, window, cx);
        s.apply.journals_dir = Some(journals_dir);
        if run_start {
            s.start(window, cx);
        }
        s
    });
    vcx.run_until_parked();
    vcx.update(|window, _| window.refresh());
    vcx.run_until_parked();
    (shell_entity, vcx)
}

fn dispatch(shell_entity: &Entity<Shell>, cx: &mut VisualTestContext, cmd: Command) {
    shell_entity.update_in(cx, |s, window, cx| s.dispatch(cmd, window, cx));
    cx.run_until_parked();
}

fn wait_model(
    shell_entity: &Entity<Shell>,
    cx: &mut VisualTestContext,
    mut pred: impl FnMut(&AppModel) -> bool,
) {
    for _ in 0..600 {
        cx.run_until_parked();
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        if shell_entity.read_with(cx, |s, cx| pred(s.model(cx))) {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("timed out waiting for AppModel predicate");
}

fn wait_apply(
    shell_entity: &Entity<Shell>,
    cx: &mut VisualTestContext,
    mut pred: impl FnMut(&vile_desktop::views::apply_sheet::ApplySheet) -> bool,
) {
    for _ in 0..800 {
        cx.run_until_parked();
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        let matched = shell_entity.read_with(cx, |s, cx| {
            s.apply.sheet().is_some_and(|sh| pred(sh.read(cx)))
        });
        if matched {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("timed out waiting for ApplySheet predicate");
}

fn click_selector(cx: &mut VisualTestContext, sel: &str) {
    let leak: &'static str = Box::leak(sel.to_string().into_boxed_str());
    let at = cx
        .debug_bounds(leak)
        .unwrap_or_else(|| panic!("{sel} is drawn"))
        .center();
    cx.simulate_click(at, Modifiers::default());
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
}

fn open_apply_via_write_command(shell_entity: &Entity<Shell>, cx: &mut VisualTestContext) {
    dispatch(shell_entity, cx, Command::Run(CommandId::WriteKeyboard));
    wait_model(shell_entity, cx, |m| {
        m.sheets.applying.is_some()
            || m.sheets
                .picker
                .as_ref()
                .is_some_and(|p| p.devices.is_some())
    });
    if shell_entity.read_with(cx, |s, cx| s.model(cx).sheets.picker.is_some()) {
        click_selector(cx, "keyboard-picker-pick-0");
    }
    wait_apply(shell_entity, cx, |sh| {
        !matches!(sh.phase(), ApplyPhase::Reviewing)
    });
}

fn edit_first_board_key(shell_entity: &Entity<Shell>, cx: &mut VisualTestContext, wire: &str) {
    let key_id = shell_entity.read_with(cx, |s, cx| {
        s.model(cx)
            .view()
            .and_then(|v| v.board.as_ref())
            .and_then(|b| b.keys.first())
            .map(|k| k.id.clone())
            .expect("first board key")
    });
    dispatch(
        shell_entity,
        cx,
        Command::ClickKey {
            id: key_id,
            toggle: false,
        },
    );
    dispatch(shell_entity, cx, Command::SubmitKeycode(wire.into()));
}

/// Scenario 1: Open fixture, edit a key, Write to keyboard, review, approve; simulator state equals
/// intended layout, verdict is synchronized, and post-write re-read matches the keyboard.
#[gpui::test]
fn e2e_1_edit_key_write_review_approve_matches_simulator(cx: &mut TestAppContext) {
    let _guard = lock_rig();
    let doc = load_doc("corne.vil");
    let kb = make_keyboard("corne-owner", Some(&doc));
    configure_rig(vec![("sim:0".into(), kb.clone())], None, None);

    let (shell_entity, cx) = mount(
        cx,
        Some(fixture_copy("e2e1", "corne.vil")),
        temp_dir("journals-e2e1"),
        true,
    );
    wait_model(&shell_entity, cx, |m| {
        !m.busy() && m.view().is_some_and(|v| v.board.is_some())
    });

    edit_first_board_key(&shell_entity, cx, "KC_Z");
    let expected_code = doc.catalog().parse("KC_Z").unwrap().code();
    let (row, col) = shell_entity.read_with(cx, |s, cx| {
        let k = &s.model(cx).view().unwrap().board.as_ref().unwrap().keys[0];
        (k.row, k.col)
    });

    open_apply_via_write_command(&shell_entity, cx);
    let sh = shell_entity.read_with(cx, |s, _| s.apply.sheet().cloned().unwrap());
    sh.read_with(cx, |sh, _| {
        let rev = sh.review().expect("review ready");
        assert!(!rev.noop);
        assert!(sh.can_approve());
        assert_eq!(rev.changes.len(), 1);
        assert_eq!(rev.changes[0].to, "KC_Z");
    });

    click_selector(cx, "apply-approve");
    wait_apply(&shell_entity, cx, |sh| {
        matches!(sh.phase(), ApplyPhase::Done(_))
    });
    sh.read_with(cx, |sh, _| {
        let v = sh.verdict().expect("verdict");
        assert!(v.synchronized);
        assert_eq!(v.lock_error, None);
    });
    {
        let kb_state = kb.lock().unwrap();
        let cols = kb_state.profile().cols;
        let at = (row * cols + col) * 2;
        assert_eq!(
            u16::from_be_bytes([kb_state.state().keymap[at], kb_state.state().keymap[at + 1]]),
            expected_code
        );
    }

    click_selector(cx, "apply-done-button");
    wait_model(&shell_entity, cx, |m| {
        !m.busy() && m.sheets.applying.is_none()
    });
    shell_entity.read_with(cx, |s, cx| {
        assert_eq!(s.model(cx).count_text(), "Matches keyboard");
    });
}

/// Scenario 2: Unlock-needing write (`QK_BOOT`): hold block appears, poll countdown runs live,
/// unlock completes, and keyboard relocks cleanly.
#[gpui::test]
fn e2e_2_unlock_needing_write_shows_hold_countdown_and_relocks(cx: &mut TestAppContext) {
    let _guard = lock_rig();
    let doc = load_doc("corne.vil");
    let kb = make_keyboard("corne-owner", Some(&doc));
    kb.lock().unwrap().hold_unlock_keys(true);
    configure_rig(
        vec![("sim:0".into(), kb.clone())],
        Some(Duration::from_millis(12)),
        None,
    );

    let (shell_entity, cx) = mount(
        cx,
        Some(fixture_copy("e2e2", "corne.vil")),
        temp_dir("journals-e2e2"),
        true,
    );
    wait_model(&shell_entity, cx, |m| {
        !m.busy() && m.view().is_some_and(|v| v.board.is_some())
    });

    edit_first_board_key(&shell_entity, cx, "QK_BOOT");
    open_apply_via_write_command(&shell_entity, cx);
    assert!(cx.debug_bounds("apply-unlock-callout").is_some());

    click_selector(cx, "apply-approve");
    wait_apply(&shell_entity, cx, |sh| {
        sh.run()
            .is_some_and(|r| r.hold.is_some() && !r.unlocked && r.max > 0 && r.counter < r.max)
    });
    assert!(cx.debug_bounds("unlock-hold-block").is_some());

    wait_apply(&shell_entity, cx, |sh| {
        matches!(sh.phase(), ApplyPhase::Done(_))
    });
    let sh = shell_entity.read_with(cx, |s, _| s.apply.sheet().cloned().unwrap());
    sh.read_with(cx, |sh, _| {
        let v = sh.verdict().expect("verdict");
        assert!(v.relocked);
        assert_eq!(v.lock_error, None);
        assert!(v.synchronized);
    });
    assert!(!kb.lock().unwrap().state().unlocked);
}

/// Scenario 3: Replug changes the device path while keeping the same UID; both `Review again` and
/// post-write read find the replugged keyboard (F2).
#[gpui::test]
fn e2e_3_replug_changes_path_and_refinds_by_uid(cx: &mut TestAppContext) {
    let _guard = lock_rig();
    let doc = load_doc("corne.vil");
    let kb = make_keyboard("corne-owner", Some(&doc));
    configure_rig(vec![("sim:0".into(), kb.clone())], None, None);

    let (shell_entity, cx) = mount(
        cx,
        Some(fixture_copy("e2e3", "corne.vil")),
        temp_dir("journals-e2e3"),
        true,
    );
    wait_model(&shell_entity, cx, |m| {
        !m.busy() && m.view().is_some_and(|v| v.board.is_some())
    });

    edit_first_board_key(&shell_entity, cx, "KC_Z");
    open_apply_via_write_command(&shell_entity, cx);

    // Unplug/replug to a new path before Retry: click Approve? No, fail a retryable review or
    // fail approve when path disappears, then replug at `"sim:replugged"` and click Review again.
    configure_rig(vec![], None, None);
    click_selector(cx, "apply-approve");
    wait_apply(&shell_entity, cx, |sh| {
        matches!(sh.phase(), ApplyPhase::Failed(_))
    });
    assert!(cx.debug_bounds("apply-retry").is_some());

    // Keyboard reconnects at a new path with the same UID.
    configure_rig(vec![("sim:replugged".into(), kb.clone())], None, None);
    click_selector(cx, "apply-retry");
    wait_apply(&shell_entity, cx, |sh| {
        matches!(sh.phase(), ApplyPhase::Review(_))
    });
    let sh = shell_entity.read_with(cx, |s, _| s.apply.sheet().cloned().unwrap());
    sh.read_with(cx, |sh, _| {
        assert_eq!(sh.path(), "sim:replugged");
    });

    click_selector(cx, "apply-approve");
    wait_apply(&shell_entity, cx, |sh| {
        matches!(sh.phase(), ApplyPhase::Done(_))
    });

    // Replug again before Done so the post-write read must also find it by UID.
    configure_rig(vec![("sim:replugged-2".into(), kb.clone())], None, None);
    click_selector(cx, "apply-done-button");
    wait_model(&shell_entity, cx, |m| {
        !m.busy() && m.sheets.applying.is_none()
    });
    shell_entity.read_with(cx, |s, cx| {
        let m = s.model(cx);
        assert_eq!(m.count_text(), "Matches keyboard");
        let toast = m.toast.as_ref().expect("post-write toast");
        assert!(
            toast.text.contains("again after the write."),
            "unexpected toast: {}",
            toast.text
        );
    });
}

/// Scenario 4: Quit, window close, CloseWindow, and Restart during an approve are held (F1).
#[gpui::test]
fn e2e_4_quit_close_and_restart_held_during_approve(cx: &mut TestAppContext) {
    let _guard = lock_rig();
    let doc = load_doc("corne.vil");
    let kb = make_keyboard("corne-owner", Some(&doc));
    let gate = WriteGate::new();
    configure_rig(vec![("sim:0".into(), kb)], None, Some(gate.clone()));

    let restarts = Rc::new(Cell::new(0));
    let counter = restarts.clone();
    cx.update(|cx| {
        cx.on_app_restart(move |_| counter.set(counter.get() + 1))
            .detach();
    });

    let (shell_entity, cx) = mount(
        cx,
        Some(fixture_copy("e2e4", "corne.vil")),
        temp_dir("journals-e2e4"),
        true,
    );
    wait_model(&shell_entity, cx, |m| {
        !m.busy() && m.view().is_some_and(|v| v.board.is_some())
    });

    edit_first_board_key(&shell_entity, cx, "KC_Z");
    open_apply_via_write_command(&shell_entity, cx);

    click_selector(cx, "apply-approve");
    gate.wait_entered();
    cx.run_until_parked();

    shell_entity.read_with(cx, |s, cx| {
        assert!(s.model(cx).writing());
        assert!(cx.global::<Writes>().0.busy());
    });

    assert!(!cx.simulate_close(), "window close refused during write");
    assert_eq!(
        cx.read_global::<Notice, _>(|n, _| n.0.as_deref().map(str::to_string))
            .as_deref(),
        Some(WRITE_RUNNING_TEXT)
    );

    cx.update(|_, cx| cx.set_global(Notice::default()));
    cx.dispatch_action(CloseWindow);
    assert_eq!(
        cx.read_global::<Notice, _>(|n, _| n.0.as_deref().map(str::to_string))
            .as_deref(),
        Some(WRITE_RUNNING_TEXT)
    );

    cx.update(|_, cx| cx.set_global(Notice::default()));
    cx.dispatch_action(Quit);
    assert_eq!(
        cx.read_global::<Notice, _>(|n, _| n.0.as_deref().map(str::to_string))
            .as_deref(),
        Some(WRITE_RUNNING_TEXT)
    );

    cx.update(|_, cx| cx.set_global(Notice::default()));
    cx.dispatch_action(Restart);
    assert_eq!(restarts.get(), 0, "restart refused during write");

    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    shell_entity.read_with(cx, |s, cx| {
        assert!(s.model(cx).sheets.applying.is_some());
        assert!(s.apply.sheet().is_some());
    });

    gate.release();
    wait_apply(&shell_entity, cx, |sh| {
        matches!(sh.phase(), ApplyPhase::Done(_))
    });
    shell_entity.read_with(cx, |s, cx| {
        assert!(!s.model(cx).writing());
        assert!(!cx.global::<Writes>().0.busy());
    });

    cx.dispatch_action(Restart);
    assert_eq!(restarts.get(), 1, "restart allowed once write finished");
    click_selector(cx, "apply-done-button");
    wait_model(&shell_entity, cx, |m| {
        !m.busy() && m.sheets.applying.is_none()
    });
    cx.dispatch_action(CloseWindow);
    cx.run_until_parked();
    shell_entity.read_with(cx, |s, cx| {
        assert!(
            s.model(cx).sheets.unsaved.is_some(),
            "dirty close prompts unsaved guard once write finished"
        );
    });
    dispatch(&shell_entity, cx, Command::UnsavedDiscard);
    assert!(cx.windows().is_empty(), "window closes once idle");
}

/// Scenario 5: Menu actions (via window dispatch and global fallback) do not run behind an open
/// sheet (F4).
#[gpui::test]
fn e2e_5_menu_actions_blocked_while_sheet_open(cx: &mut TestAppContext) {
    let _guard = lock_rig();
    let doc = load_doc("corne.vil");
    let kb = make_keyboard("corne-owner", Some(&doc));
    configure_rig(vec![("sim:0".into(), kb)], None, None);

    let (shell_entity, cx) = mount(
        cx,
        Some(fixture_copy("e2e5", "corne.vil")),
        temp_dir("journals-e2e5"),
        true,
    );
    wait_model(&shell_entity, cx, |m| {
        !m.busy() && m.view().is_some_and(|v| v.board.is_some())
    });

    edit_first_board_key(&shell_entity, cx, "KC_Z");
    let before = shell_entity.read_with(cx, |s, cx| {
        let m = s.model(cx);
        assert!(m.view().unwrap().can_undo);
        (m.view().unwrap().layers[0][0].wire.clone(), m.ui.layer)
    });

    open_apply_via_write_command(&shell_entity, cx);
    shell_entity.read_with(cx, |s, cx| {
        assert!(s.model(cx).menu_blocked());
    });

    cx.dispatch_action(menus::RunCommand {
        id: CommandId::Undo,
    });
    cx.dispatch_action(menus::RunCommand {
        id: CommandId::ClearLayer,
    });
    cx.update(|_, cx| {
        shell::run_global(
            &menus::RunCommand {
                id: CommandId::Undo,
            },
            cx,
        );
        shell::run_global(
            &menus::RunCommand {
                id: CommandId::ClearKeys,
            },
            cx,
        );
    });
    cx.run_until_parked();

    shell_entity.read_with(cx, |s, cx| {
        let m = s.model(cx);
        let after = (m.view().unwrap().layers[0][0].wire.clone(), m.ui.layer);
        assert_eq!(before, after, "menu commands must not run behind a modal");
    });
}

/// Scenario 6: Open from keyboard and Compare with keyboard work across a multi-keyboard
/// simulator setup and reject mismatched UIDs.
#[gpui::test]
fn e2e_6_compare_and_open_from_keyboard(cx: &mut TestAppContext) {
    let _guard = lock_rig();
    let v32 = load_doc("corne_v32.vil");
    let kb_corne = make_keyboard("corne-owner", Some(&v32));
    let kb_crkbd = make_keyboard("crkbd-vial", None);
    configure_rig(
        vec![("sim:0".into(), kb_corne), ("sim:1".into(), kb_crkbd)],
        None,
        None,
    );

    let (shell_entity, cx) = mount(cx, None, temp_dir("journals-e2e6"), false);

    // Open from keyboard picks `corne-owner` (index 0).
    dispatch(&shell_entity, cx, Command::Run(CommandId::OpenKeyboard));
    wait_model(&shell_entity, cx, |m| {
        m.sheets
            .picker
            .as_ref()
            .is_some_and(|p| p.devices.is_some())
    });
    click_selector(cx, "keyboard-picker-pick-0");
    wait_model(&shell_entity, cx, |m| {
        !m.busy() && m.sheets.picker.is_none()
    });
    shell_entity.read_with(cx, |s, cx| {
        let m = s.model(cx);
        let view = m.view().unwrap();
        assert!(view.keyboard.is_some());
        assert!(view.board.is_some());
        assert_eq!(toolbar::state(m).doc_type, "Read from keyboard");
    });

    // Open a file copy, then Compare with keyboard refuses the mismatched `crkbd-vial` UID.
    let copy = fixture_copy("e2e6", "corne.vil");
    shell_entity.update_in(cx, |s, window, cx| {
        let mut session = Session::new();
        session.open_path(&copy).unwrap();
        let writes = cx.global::<Writes>().0.clone();
        s.state.update(cx, |st, _| {
            let mut m = AppModel::with_session(session, PLATFORM, Settings::default());
            m.set_write_guard(writes);
            st.model = m;
        });
        s.start(window, cx);
    });
    wait_model(&shell_entity, cx, |m| {
        !m.busy() && m.view().is_some_and(|v| v.board.is_some())
    });

    dispatch(&shell_entity, cx, Command::Run(CommandId::CompareKeyboard));
    wait_model(&shell_entity, cx, |m| {
        m.sheets
            .picker
            .as_ref()
            .is_some_and(|p| p.devices.is_some())
    });
    assert!(cx.debug_bounds("keyboard-picker-pick-0").is_some());
    assert!(cx.debug_bounds("keyboard-picker-pick-1").is_none());

    click_selector(cx, "keyboard-picker-pick-0");
    wait_model(&shell_entity, cx, |m| {
        !m.busy() && m.sheets.picker.is_none()
    });
    shell_entity.read_with(cx, |s, cx| {
        let m = s.model(cx);
        assert_eq!(m.view().unwrap().diff_base, "device");
        assert!(m.count_text().contains("vs keyboard"));
    });
}

struct TempTrashBackend {
    root: PathBuf,
    trash_dir: PathBuf,
}

impl JournalBackend for TempTrashBackend {
    fn list(&self) -> Result<Vec<JournalDto>, String> {
        list_journals(&self.root)
    }

    fn trash(&self, names: &[String]) -> Result<usize, String> {
        std::fs::create_dir_all(&self.trash_dir).map_err(|e| e.to_string())?;
        for name in names {
            if !is_journal_name(name) {
                return Err(format!("not a journal name: {name}"));
            }
            let src = self.root.join(name);
            if !src.is_dir() {
                return Err(format!("missing journal folder: {name}"));
            }
            std::fs::rename(&src, self.trash_dir.join(name)).map_err(|e| e.to_string())?;
        }
        Ok(names.len())
    }
}

/// Scenario 7: Writing creates a journal in the journals root; CleanJournals lists it and moves it
/// safely into the trash folder without touching real Trash or real app data dir.
#[gpui::test]
fn e2e_7_journals_list_after_write_and_trash_one(cx: &mut TestAppContext) {
    let _guard = lock_rig();
    let doc = load_doc("corne.vil");
    let kb = make_keyboard("corne-owner", Some(&doc));
    configure_rig(vec![("sim:0".into(), kb)], None, None);

    let journals_dir = temp_dir("journals-e2e7");
    let trash_dir = temp_dir("trash-e2e7");

    let (shell_entity, cx) = mount(
        cx,
        Some(fixture_copy("e2e7", "corne.vil")),
        journals_dir.clone(),
        true,
    );
    shell_entity.update(cx, |s, _| {
        s.journals.backend = Some(Arc::new(TempTrashBackend {
            root: journals_dir.clone(),
            trash_dir: trash_dir.clone(),
        }));
    });
    wait_model(&shell_entity, cx, |m| {
        !m.busy() && m.view().is_some_and(|v| v.board.is_some())
    });

    edit_first_board_key(&shell_entity, cx, "KC_Z");
    open_apply_via_write_command(&shell_entity, cx);
    click_selector(cx, "apply-approve");
    wait_apply(&shell_entity, cx, |sh| {
        matches!(sh.phase(), ApplyPhase::Done(_))
    });
    click_selector(cx, "apply-done-button");
    wait_model(&shell_entity, cx, |m| {
        !m.busy() && m.sheets.applying.is_none()
    });

    dispatch(&shell_entity, cx, Command::Run(CommandId::CleanJournals));
    for _ in 0..400 {
        cx.run_until_parked();
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        let ready = shell_entity.read_with(cx, |s, cx| {
            s.journals
                .sheet()
                .is_some_and(|sh| !sh.read(cx).is_loading() && !sh.read(cx).is_busy())
        });
        if ready {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }

    let created_name = shell_entity.read_with(cx, |s, cx| {
        let sh = s.journals.sheet().unwrap().read(cx);
        assert_eq!(sh.journals().len(), 1);
        let j = &sh.journals()[0];
        assert!(j.finished, "finished journal expected");
        assert!(j.readable, "readable journal expected");
        assert!(is_journal_name(&j.name));
        j.name.clone()
    });

    click_selector(cx, "journal-row-0");
    click_selector(cx, "journals-trash");
    wait_model(&shell_entity, cx, |m| {
        m.toast
            .as_ref()
            .is_some_and(|t| t.text == "Moved 1 journal to the Trash")
    });

    assert!(!journals_dir.join(&created_name).exists());
    assert!(trash_dir.join(&created_name).is_dir());
    assert!(cx.debug_bounds("journals-empty").is_some());
}

/// Scenario 8: Combo triggers picked on the board + output assignment write to the simulator
/// keyboard and read back identically into a fresh window.
#[gpui::test]
fn e2e_8_combo_board_triggers_write_and_readback(cx: &mut TestAppContext) {
    let _guard = lock_rig();
    let doc = load_doc("corne.vil");
    let kb = make_keyboard("corne-owner", Some(&doc));
    configure_rig(vec![("sim:0".into(), kb.clone())], None, None);

    let (shell_entity, cx) = mount(
        cx,
        Some(fixture_copy("e2e8", "corne.vil")),
        temp_dir("journals-e2e8"),
        true,
    );
    wait_model(&shell_entity, cx, |m| {
        !m.busy() && m.view().is_some_and(|v| v.board.is_some())
    });

    dispatch(&shell_entity, cx, Command::Run(CommandId::PanelCombos));
    dispatch(&shell_entity, cx, Command::ToggleTriggers(0));

    let (q_id, w_id) = shell_entity.read_with(cx, |s, cx| {
        let l0 = &s.model(cx).view().unwrap().layers[0];
        (
            l0.iter().find(|c| c.wire == "KC_Q").unwrap().id.clone(),
            l0.iter().find(|c| c.wire == "KC_W").unwrap().id.clone(),
        )
    });
    dispatch(
        &shell_entity,
        cx,
        Command::ClickKey {
            id: q_id,
            toggle: false,
        },
    );
    dispatch(
        &shell_entity,
        cx,
        Command::ClickKey {
            id: w_id,
            toggle: false,
        },
    );
    dispatch(&shell_entity, cx, Command::FinishTriggers);

    dispatch(
        &shell_entity,
        cx,
        Command::SelectField("combo[0][4]".into()),
    );
    let esc = shell_entity.read_with(cx, |s, cx| {
        s.model(cx).session().keycode_view("KC_ESC").unwrap()
    });
    dispatch(&shell_entity, cx, Command::Assign(esc.clone()));

    open_apply_via_write_command(&shell_entity, cx);
    click_selector(cx, "apply-approve");
    wait_apply(&shell_entity, cx, |sh| {
        matches!(sh.phase(), ApplyPhase::Done(_))
    });
    click_selector(cx, "apply-done-button");
    wait_model(&shell_entity, cx, |m| {
        !m.busy() && m.sheets.applying.is_none()
    });

    // Read back from the simulator keyboard into the UI (discarding unsaved file dirty flag
    // since changes were written to the keyboard) and verify the combo persisted.
    dispatch(&shell_entity, cx, Command::Run(CommandId::OpenKeyboard));
    dispatch(&shell_entity, cx, Command::UnsavedDiscard);
    wait_model(&shell_entity, cx, |m| {
        m.sheets
            .picker
            .as_ref()
            .is_some_and(|p| p.devices.is_some())
    });
    click_selector(cx, "keyboard-picker-pick-0");
    wait_model(&shell_entity, cx, |m| {
        !m.busy() && m.sheets.picker.is_none()
    });
    shell_entity.read_with(cx, |s, cx| {
        let combo0 = &s.model(cx).view().unwrap().combos[0];
        assert!(combo0.keys.iter().any(|k| k == "KC_Q"));
        assert!(combo0.keys.iter().any(|k| k == "KC_W"));
        assert_eq!(combo0.output, esc.wire);
    });
}
