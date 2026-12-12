//! Ports all 14 `lib/updater.test.ts` cases onto [`vile_app_core::update`].

use std::collections::VecDeque;
use std::path::Path;

use vile_app_core::app::ToastRun;
use vile_app_core::guards::WRITE_RUNNING_TEXT;
use vile_app_core::registry::CommandId;
use vile_app_core::update::{
    CHECK_INTERVAL_MS, CHECK_TIMEOUT_MS, FIRST_CHECK_MS, UNSUPPORTED_REASON, UpdateNotice,
    UpdatePhase, UpdaterController, UpdaterPorts, UpdaterStatus, bundle_support_reason,
    parse_auto_checks, update_command_reason,
};

#[derive(Debug, Clone)]
struct FakeUpdate {
    id: usize,
    version: String,
    fail_download: Option<String>,
    fail_install: Option<String>,
}

struct FakePorts {
    storage_value: Option<String>,
    storage_throws: bool,
    support_result: Result<(), &'static str>,
    current_version: String,
    checks: VecDeque<Result<Option<FakeUpdate>, String>>,
    check_timeouts: Vec<u64>,
    downloads: Vec<usize>,
    installs: Vec<usize>,
    closed: Vec<usize>,
    restarts: Vec<bool>,
    notices: Vec<UpdateNotice>,
    warnings: Vec<(String, String)>,
    unsaved: bool,
    restart_dialogs: usize,
    writing: bool,
}

impl FakePorts {
    fn new() -> Self {
        Self {
            storage_value: None,
            storage_throws: false,
            support_result: Ok(()),
            current_version: "0.8.0".into(),
            checks: VecDeque::new(),
            check_timeouts: Vec::new(),
            downloads: Vec::new(),
            installs: Vec::new(),
            closed: Vec::new(),
            restarts: Vec::new(),
            notices: Vec::new(),
            warnings: Vec::new(),
            unsaved: false,
            restart_dialogs: 0,
            writing: false,
        }
    }

    fn push_update(&mut self, id: usize, version: &str) {
        self.checks.push_back(Ok(Some(FakeUpdate {
            id,
            version: version.into(),
            fail_download: None,
            fail_install: None,
        })));
    }
}

impl UpdaterPorts for FakePorts {
    type Update = FakeUpdate;

    fn update_support(&mut self) -> Result<(), &'static str> {
        self.support_result
    }

    fn current_version(&self) -> String {
        self.current_version.clone()
    }

    fn check(&mut self, timeout_ms: u64) -> Result<Option<Self::Update>, String> {
        self.check_timeouts.push(timeout_ms);
        self.checks.pop_front().unwrap_or(Ok(None))
    }

    fn update_version(&self, update: &Self::Update) -> String {
        update.version.clone()
    }

    fn download(&mut self, update: &Self::Update) -> Result<(), String> {
        self.downloads.push(update.id);
        match &update.fail_download {
            Some(e) => Err(e.clone()),
            None => Ok(()),
        }
    }

    fn install(&mut self, update: &Self::Update) -> Result<(), String> {
        self.installs.push(update.id);
        match &update.fail_install {
            Some(e) => Err(e.clone()),
            None => Ok(()),
        }
    }

    fn close(&mut self, update: Self::Update) {
        self.closed.push(update.id);
    }

    fn restart_app(&mut self, discard: bool) -> Result<(), String> {
        self.restarts.push(discard);
        Ok(())
    }

    fn notify(&mut self, notice: UpdateNotice) {
        self.notices.push(notice);
    }

    fn has_unsaved_work(&self) -> bool {
        self.unsaved
    }

    fn open_restart_dialog(&mut self) {
        self.restart_dialogs += 1;
    }

    fn write_in_progress(&self) -> bool {
        self.writing
    }

    fn warn(&mut self, message: &str, detail: &str) {
        self.warnings.push((message.into(), detail.into()));
    }

    fn read_auto_checks(&self) -> bool {
        if self.storage_throws {
            false
        } else {
            parse_auto_checks(self.storage_value.as_deref())
        }
    }

    fn write_auto_checks(&mut self, on: bool) {
        if !self.storage_throws {
            self.storage_value = Some(if on { "on" } else { "off" }.into());
        }
    }
}

/// vitest: lib/updater.test.ts "automatic checks > stay off when the key is missing, even if the timers run"
#[test]
fn auto_checks_stay_off_when_missing() {
    let mut ports = FakePorts::new();
    let mut ctrl = UpdaterController::new();
    ctrl.start(&mut ports);
    assert!(!ctrl.auto_checks());
    assert_eq!(ctrl.next_due_ms(), None);

    ctrl.fire_due(FIRST_CHECK_MS + CHECK_INTERVAL_MS * 2, &mut ports);
    assert!(ports.check_timeouts.is_empty());
}

/// vitest: lib/updater.test.ts "automatic checks > are on only for the exact value on, and unreadable storage means off"
#[test]
fn auto_checks_require_exact_on_and_handle_unreadable_storage() {
    assert!(!parse_auto_checks(None));
    assert!(!parse_auto_checks(Some("")));
    assert!(!parse_auto_checks(Some("true")));
    assert!(!parse_auto_checks(Some("ON")));
    assert!(parse_auto_checks(Some("on")));

    let mut ports = FakePorts::new();
    ports.storage_value = Some("on".into());
    ports.storage_throws = true;
    let mut ctrl = UpdaterController::new();
    ctrl.start(&mut ports);
    assert!(!ctrl.auto_checks());
}

/// vitest: lib/updater.test.ts "automatic checks > check 10 seconds after start, then every 24 hours, when on"
#[test]
fn auto_checks_follow_10s_and_24h_cadence() {
    let mut ports = FakePorts::new();
    ports.storage_value = Some("on".into());
    let mut ctrl = UpdaterController::new();
    ctrl.start(&mut ports);
    assert!(ctrl.auto_checks());
    assert_eq!(ctrl.next_due_ms(), Some(FIRST_CHECK_MS));

    ctrl.fire_due(FIRST_CHECK_MS - 1, &mut ports);
    assert_eq!(ports.check_timeouts.len(), 0);

    ctrl.fire_due(FIRST_CHECK_MS, &mut ports);
    assert_eq!(ports.check_timeouts, vec![CHECK_TIMEOUT_MS]);
    assert_eq!(ctrl.next_due_ms(), Some(FIRST_CHECK_MS + CHECK_INTERVAL_MS));

    ctrl.fire_due(FIRST_CHECK_MS + CHECK_INTERVAL_MS, &mut ports);
    assert_eq!(ports.check_timeouts.len(), 2);
}

/// vitest: lib/updater.test.ts "automatic checks > stay silent when they fail"
#[test]
fn auto_checks_stay_silent_on_failure() {
    let mut ports = FakePorts::new();
    ports.storage_value = Some("on".into());
    ports.checks.push_back(Err("network down".into()));
    let mut ctrl = UpdaterController::new();
    ctrl.start(&mut ports);

    ctrl.fire_due(FIRST_CHECK_MS, &mut ports);
    assert!(ports.notices.is_empty());
    assert_eq!(ports.warnings.len(), 1);
    assert_eq!(ctrl.phase(), UpdatePhase::Error);
}

/// vitest: lib/updater.test.ts "automatic checks > announce each downloaded version once"
#[test]
fn auto_checks_announce_each_version_once() {
    let mut ports = FakePorts::new();
    ports.storage_value = Some("on".into());
    ports.push_update(1, "0.9.0");
    ports.push_update(2, "0.9.0");
    let mut ctrl = UpdaterController::new();
    ctrl.start(&mut ports);

    ctrl.fire_due(FIRST_CHECK_MS, &mut ports);
    assert_eq!(ports.downloads, vec![1]);
    assert_eq!(ports.notices.len(), 1);
    assert!(ports.notices[0].sticky);
    assert_eq!(
        ports.notices[0].action,
        Some(("Restart to update".into(), ToastRun::RestartToUpdate))
    );

    ctrl.fire_due(FIRST_CHECK_MS + CHECK_INTERVAL_MS, &mut ports);
    assert_eq!(ports.downloads, vec![1]);
    assert_eq!(ports.closed, vec![2]);
    assert_eq!(ports.notices.len(), 1);
}

/// vitest: lib/updater.test.ts "manual checks > say the running version is up to date"
#[test]
fn manual_check_says_running_version_up_to_date() {
    let mut ports = FakePorts::new();
    ports.current_version = "0.8.0".into();
    ports.checks.push_back(Ok(None));
    let mut ctrl = UpdaterController::new();
    ctrl.start(&mut ports);

    ctrl.check_now(true, &mut ports);
    assert_eq!(ports.notices.len(), 1);
    assert!(!ports.notices[0].error);
    assert!(ports.notices[0].text.contains("0.8.0"));
}

/// vitest: lib/updater.test.ts "manual checks > show an error toast with the detail when the check fails"
#[test]
fn manual_check_shows_error_toast_with_detail() {
    let mut ports = FakePorts::new();
    ports.checks.push_back(Err("HTTP 503".into()));
    let mut ctrl = UpdaterController::new();
    ctrl.start(&mut ports);

    ctrl.check_now(true, &mut ports);
    assert_eq!(ports.notices.len(), 1);
    assert!(ports.notices[0].error);
    assert_eq!(ports.notices[0].detail.as_deref(), Some("HTTP 503"));
}

/// vitest: lib/updater.test.ts "manual checks > show the update_support reason and never check in a development build"
#[test]
fn manual_check_reports_unsupported_dev_build_without_checking() {
    assert_eq!(
        bundle_support_reason(
            true,
            "macos",
            Some(Path::new("/Applications/vile.app/Contents/MacOS/vile")),
            false,
        ),
        Err(UNSUPPORTED_REASON)
    );
    let mut ports = FakePorts::new();
    ports.support_result = Err(UNSUPPORTED_REASON);
    let mut ctrl = UpdaterController::new();
    ctrl.start(&mut ports);

    ctrl.check_now(true, &mut ports);
    assert!(ports.check_timeouts.is_empty());
    assert_eq!(ports.notices.len(), 1);
    assert_eq!(ports.notices[0].text, UNSUPPORTED_REASON);
}

#[test]
fn self_updates_require_a_supported_install_location() {
    for executable in ["/usr/bin/vile-app", "/usr/bin/vile"] {
        assert!(bundle_support_reason(false, "linux", Some(Path::new(executable)), false).is_ok());
    }
    assert!(bundle_support_reason(false, "linux", None, true).is_ok());
    for executable in ["/usr/local/bin/vile-app", "/usr/bin/unrelated"] {
        assert_eq!(
            bundle_support_reason(false, "linux", Some(Path::new(executable)), false),
            Err(UNSUPPORTED_REASON)
        );
    }
    assert_eq!(
        bundle_support_reason(false, "windows", None, false),
        Err(UNSUPPORTED_REASON)
    );
}

/// vitest: lib/updater.test.ts "manual checks > work while automatic checks are off"
#[test]
fn manual_check_works_while_auto_checks_off() {
    let mut ports = FakePorts::new();
    ports.push_update(1, "0.9.1");
    let mut ctrl = UpdaterController::new();
    ctrl.start(&mut ports);
    assert!(!ctrl.auto_checks());

    ctrl.check_now(true, &mut ports);
    assert_eq!(ports.downloads, vec![1]);
    assert!(ctrl.has_ready_update());
}

/// vitest: lib/updater.test.ts "restart > waits while a keyboard write runs"
#[test]
fn restart_waits_while_keyboard_write_runs() {
    let mut ports = FakePorts::new();
    ports.push_update(1, "0.9.0");
    let mut ctrl = UpdaterController::new();
    ctrl.start(&mut ports);
    ctrl.check_now(true, &mut ports);

    ports.writing = true;
    ctrl.request_restart(&mut ports);
    assert!(ports.installs.is_empty());
    assert!(ports.restarts.is_empty());
    assert_eq!(ports.notices.last().unwrap().text, WRITE_RUNNING_TEXT);
}

/// vitest: lib/updater.test.ts "restart > opens the unsaved dialog and does not install while work is unsaved"
#[test]
fn restart_opens_unsaved_dialog_without_installing() {
    let mut ports = FakePorts::new();
    ports.push_update(1, "0.9.0");
    let mut ctrl = UpdaterController::new();
    ctrl.start(&mut ports);
    ctrl.check_now(true, &mut ports);

    ports.unsaved = true;
    ctrl.request_restart(&mut ports);
    assert_eq!(ports.restart_dialogs, 1);
    assert!(ports.installs.is_empty());
}

/// vitest: lib/updater.test.ts "restart > installs, then restarts with the discard choice"
#[test]
fn restart_installs_and_restarts_with_discard() {
    let mut ports = FakePorts::new();
    ports.push_update(1, "0.9.0");
    let mut ctrl = UpdaterController::new();
    ctrl.start(&mut ports);
    ctrl.check_now(true, &mut ports);

    ctrl.finish_restart(true, &mut ports);
    assert_eq!(ports.installs, vec![1]);
    assert_eq!(ports.restarts, vec![true]);
}

/// vitest: lib/updater.test.ts "restart > drops the cached update after an install failure, so the next check downloads it again"
#[test]
fn restart_drops_cached_update_on_install_failure() {
    let mut ports = FakePorts::new();
    ports.checks.push_back(Ok(Some(FakeUpdate {
        id: 1,
        version: "0.9.0".into(),
        fail_download: None,
        fail_install: Some("disk full".into()),
    })));
    ports.push_update(2, "0.9.0");
    let mut ctrl = UpdaterController::new();
    ctrl.start(&mut ports);
    ctrl.check_now(true, &mut ports);
    assert!(ctrl.has_ready_update());

    ctrl.finish_restart(false, &mut ports);
    assert!(!ctrl.has_ready_update());
    assert_eq!(ports.closed, vec![1]);
    assert_eq!(
        ports.notices.last().unwrap().detail.as_deref(),
        Some("disk full")
    );

    ctrl.check_now(true, &mut ports);
    assert_eq!(ports.downloads, vec![1, 2]);
}

/// vitest: lib/updater.test.ts "restart > explains the palette restart and toggle commands"
#[test]
fn palette_explains_restart_and_toggle_commands() {
    let idle = UpdaterStatus::default();
    assert_eq!(
        update_command_reason(CommandId::RestartToUpdate, idle),
        "No update is ready"
    );
    assert_eq!(
        update_command_reason(CommandId::AutoUpdatesOff, idle),
        "Automatic update checks are already off"
    );
    assert_eq!(update_command_reason(CommandId::AutoUpdatesOn, idle), "");

    let ready_writing = UpdaterStatus {
        ready: true,
        writing: true,
        auto_checks: true,
        ..idle
    };
    assert_eq!(
        update_command_reason(CommandId::RestartToUpdate, ready_writing),
        WRITE_RUNNING_TEXT
    );
    assert_eq!(
        update_command_reason(CommandId::AutoUpdatesOn, ready_writing),
        "Automatic update checks are already on"
    );
    assert_eq!(
        update_command_reason(CommandId::AutoUpdatesOff, ready_writing),
        ""
    );

    let unsupported = UpdaterStatus {
        support_reason: Some(UNSUPPORTED_REASON),
        ..idle
    };
    assert_eq!(
        update_command_reason(CommandId::CheckUpdates, unsupported),
        UNSUPPORTED_REASON
    );
    assert_eq!(
        update_command_reason(CommandId::RestartToUpdate, unsupported),
        UNSUPPORTED_REASON
    );
}
