//! Update checks and restart state machine (`lib/updater.svelte.ts` and `update_support` in
//! `src-tauri/src/main.rs`).
//!
//! Signature verification and archive installation live in `vile-desktop::updater`. This module
//! holds the platform/bundle support checks, constants, palette command reasons, and the
//! port-driven state machine so every case from `lib/updater.test.ts` runs headlessly.

use std::path::Path;

use crate::app::ToastRun;
use crate::guards::WRITE_RUNNING_TEXT;
use crate::registry::CommandId;

/// Settings / storage key for opt-in automatic update checks.
pub const UPDATE_CHECKS_KEY: &str = "vile.updateChecks";
/// Delay after startup before the first automatic update check runs.
pub const FIRST_CHECK_MS: u64 = 10_000;
/// Cadence between periodic automatic update checks.
pub const CHECK_INTERVAL_MS: u64 = 24 * 60 * 60 * 1000;
/// Timeout applied to each update manifest/check request.
pub const CHECK_TIMEOUT_MS: u64 = 30_000;
/// Reason shown when running outside a packaged distributable bundle.
pub const UNSUPPORTED_REASON: &str = "Updates are only supported in a packaged build";
/// Executable path used by the current Debian package.
pub const DEBIAN_EXECUTABLE: &str = "/usr/bin/vile-app";

/// Identifies executable locations used by the current and original Debian packages.
pub fn is_debian_executable(exe: &Path) -> bool {
    exe == Path::new(DEBIAN_EXECUTABLE) || exe == Path::new("/usr/bin/vile")
}

/// Current phase of the updater state machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UpdatePhase {
    #[default]
    Idle,
    Checking,
    Downloading,
    Error,
}

/// Snapshot used to compute command availability and reasons for the palette and menus.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct UpdaterStatus {
    /// None when updates are supported on this build/install location; Some(reason) otherwise.
    pub support_reason: Option<&'static str>,
    /// Current phase.
    pub phase: UpdatePhase,
    /// A downloaded update is staged and waiting for restart.
    pub ready: bool,
    /// Opt-in automatic checks are enabled.
    pub auto_checks: bool,
    /// A keyboard write is currently running.
    pub writing: bool,
}

/// Toast notification emitted by the updater state machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateNotice {
    pub text: String,
    pub error: bool,
    pub action: Option<(String, ToastRun)>,
    pub detail: Option<String>,
    pub sticky: bool,
}

/// Only the exact value `"on"` enables automatic checks. Anything else (including `None`) means off.
pub fn parse_auto_checks(value: Option<&str>) -> bool {
    value == Some("on")
}

/// Checks whether self-updating is supported for the given build mode and executable location.
pub fn bundle_support_reason(
    is_debug: bool,
    os: &str,
    exe_path: Option<&Path>,
    has_appimage_env: bool,
) -> Result<(), &'static str> {
    if is_debug {
        return Err(UNSUPPORTED_REASON);
    }
    match os {
        "macos" => {
            let Some(exe) = exe_path else {
                return Err(UNSUPPORTED_REASON);
            };
            let s = exe.to_string_lossy();
            if s.contains("/AppTranslocation/") {
                return Err("Move vile.app to Applications before updating");
            }
            let in_app_bundle = exe.ancestors().any(|p| {
                p.extension().and_then(|e| e.to_str()) == Some("app")
                    && p.parent() == Some(Path::new("/Applications"))
            });
            if !in_app_bundle {
                return Err("Move vile.app to Applications to install updates automatically");
            }
            Ok(())
        }
        "linux" => {
            if has_appimage_env || exe_path.is_some_and(is_debian_executable) {
                Ok(())
            } else {
                Err(UNSUPPORTED_REASON)
            }
        }
        _ => Err(UNSUPPORTED_REASON),
    }
}

/// Explains why an update command is disabled in the palette or menu, or returns `""`.
pub fn update_command_reason(id: CommandId, status: UpdaterStatus) -> &'static str {
    match id {
        CommandId::CheckUpdates => {
            if let Some(reason) = status.support_reason {
                reason
            } else {
                match status.phase {
                    UpdatePhase::Checking => "Checking for updates",
                    UpdatePhase::Downloading => "Downloading update",
                    UpdatePhase::Idle | UpdatePhase::Error => "",
                }
            }
        }
        CommandId::RestartToUpdate => {
            if let Some(reason) = status.support_reason {
                reason
            } else if !status.ready {
                "No update is ready"
            } else if status.writing {
                WRITE_RUNNING_TEXT
            } else {
                ""
            }
        }
        CommandId::AutoUpdatesOn => {
            if let Some(reason) = status.support_reason {
                reason
            } else if status.auto_checks {
                "Automatic update checks are already on"
            } else {
                ""
            }
        }
        CommandId::AutoUpdatesOff if !status.auto_checks => {
            "Automatic update checks are already off"
        }
        _ => "",
    }
}

/// Host ports required by [`UpdaterController`]. Production code and unit tests supply concrete
/// implementations.
pub trait UpdaterPorts {
    type Update;

    fn update_support(&mut self) -> Result<(), &'static str>;
    fn current_version(&self) -> String;
    fn check(&mut self, timeout_ms: u64) -> Result<Option<Self::Update>, String>;
    fn update_version(&self, update: &Self::Update) -> String;
    fn download(&mut self, update: &Self::Update) -> Result<(), String>;
    fn install(&mut self, update: &Self::Update) -> Result<(), String>;
    fn close(&mut self, update: Self::Update);
    fn restart_app(&mut self, discard: bool) -> Result<(), String>;
    fn notify(&mut self, notice: UpdateNotice);
    fn has_unsaved_work(&self) -> bool;
    fn open_restart_dialog(&mut self);
    fn write_in_progress(&self) -> bool;
    fn warn(&mut self, message: &str, detail: &str);
    fn read_auto_checks(&self) -> bool;
    fn write_auto_checks(&mut self, on: bool);
}

/// Stateful controller coordinating automatic timers, download caching, and guarded restarts.
pub struct UpdaterController<U> {
    phase: UpdatePhase,
    support_reason: Option<&'static str>,
    ready: Option<(String, U)>,
    announced_version: Option<String>,
    auto_checks: bool,
    started: bool,
    next_due_ms: Option<u64>,
}

impl<U> Default for UpdaterController<U> {
    fn default() -> Self {
        Self::new()
    }
}

impl<U> UpdaterController<U> {
    pub fn new() -> Self {
        Self {
            phase: UpdatePhase::Idle,
            support_reason: None,
            ready: None,
            announced_version: None,
            auto_checks: false,
            started: false,
            next_due_ms: None,
        }
    }

    /// Initializes automatic check state from persistent storage and schedules the first check
    /// (`FIRST_CHECK_MS`) if automatic checks are `"on"`.
    pub fn start<P: UpdaterPorts<Update = U>>(&mut self, ports: &mut P) {
        self.started = true;
        self.support_reason = ports.update_support().err();
        self.auto_checks = ports.read_auto_checks();
        self.next_due_ms = self.auto_checks.then_some(FIRST_CHECK_MS);
    }

    pub fn phase(&self) -> UpdatePhase {
        self.phase
    }

    pub fn auto_checks(&self) -> bool {
        self.auto_checks
    }

    pub fn has_ready_update(&self) -> bool {
        self.ready.is_some()
    }

    pub fn next_due_ms(&self) -> Option<u64> {
        self.next_due_ms
    }

    pub fn status<P: UpdaterPorts<Update = U>>(&self, ports: &P) -> UpdaterStatus {
        UpdaterStatus {
            support_reason: self.support_reason,
            phase: self.phase,
            ready: self.ready.is_some(),
            auto_checks: self.auto_checks,
            writing: ports.write_in_progress(),
        }
    }

    /// Advances simulated/host timer ticks by checking if an automatic check is due.
    pub fn fire_due<P: UpdaterPorts<Update = U>>(&mut self, elapsed_ms: u64, ports: &mut P) {
        let Some(due) = self.next_due_ms else {
            return;
        };
        if elapsed_ms < due || !self.auto_checks {
            return;
        }
        self.next_due_ms = Some(due + CHECK_INTERVAL_MS);
        self.check_now(false, ports);
    }

    /// Enables or disables automatic checks.
    pub fn set_auto_checks<P: UpdaterPorts<Update = U>>(&mut self, on: bool, ports: &mut P) {
        self.auto_checks = on;
        ports.write_auto_checks(on);
        self.next_due_ms = if on { Some(CHECK_INTERVAL_MS) } else { None };
    }

    /// Runs a manual (`manual = true`) or automatic (`manual = false`) update check.
    pub fn check_now<P: UpdaterPorts<Update = U>>(&mut self, manual: bool, ports: &mut P) {
        if let Err(reason) = ports.update_support() {
            self.support_reason = Some(reason);
            if manual {
                ports.notify(UpdateNotice {
                    text: reason.to_string(),
                    error: false,
                    action: None,
                    detail: None,
                    sticky: false,
                });
            }
            return;
        }
        self.support_reason = None;
        if !manual && !self.auto_checks {
            return;
        }
        if matches!(self.phase, UpdatePhase::Checking | UpdatePhase::Downloading) {
            return;
        }
        self.phase = UpdatePhase::Checking;
        match ports.check(CHECK_TIMEOUT_MS) {
            Err(detail) => {
                self.phase = UpdatePhase::Error;
                if manual {
                    ports.notify(UpdateNotice {
                        text: "Could not check for updates".into(),
                        error: true,
                        action: None,
                        detail: Some(detail),
                        sticky: false,
                    });
                } else {
                    ports.warn("Automatic update check failed", &detail);
                }
            }
            Ok(None) => {
                self.phase = UpdatePhase::Idle;
                if manual {
                    let ver = ports.current_version();
                    ports.notify(UpdateNotice {
                        text: format!("vile {ver} is up to date"),
                        error: false,
                        action: None,
                        detail: None,
                        sticky: false,
                    });
                }
            }
            Ok(Some(update)) => {
                let ver = ports.update_version(&update);
                if self.ready.as_ref().is_some_and(|(v, _)| v == &ver)
                    || (!manual && self.announced_version.as_deref() == Some(ver.as_str()))
                {
                    ports.close(update);
                    self.phase = UpdatePhase::Idle;
                    return;
                }
                self.phase = UpdatePhase::Downloading;
                match ports.download(&update) {
                    Err(detail) => {
                        ports.close(update);
                        self.phase = UpdatePhase::Error;
                        if manual {
                            ports.notify(UpdateNotice {
                                text: "Could not download update".into(),
                                error: true,
                                action: None,
                                detail: Some(detail),
                                sticky: false,
                            });
                        } else {
                            ports.warn("Automatic update download failed", &detail);
                        }
                    }
                    Ok(()) => {
                        if let Some((_, old)) = self.ready.replace((ver.clone(), update)) {
                            ports.close(old);
                        }
                        self.announced_version = Some(ver.clone());
                        self.phase = UpdatePhase::Idle;
                        ports.notify(UpdateNotice {
                            text: format!("vile {ver} is ready to install"),
                            error: false,
                            action: Some(("Restart to update".into(), ToastRun::RestartToUpdate)),
                            detail: None,
                            sticky: true,
                        });
                    }
                }
            }
        }
    }

    /// Handles a restart request from toast or palette, checking write and unsaved guards.
    pub fn request_restart<P: UpdaterPorts<Update = U>>(&mut self, ports: &mut P) {
        if ports.write_in_progress() {
            ports.notify(UpdateNotice {
                text: WRITE_RUNNING_TEXT.into(),
                error: true,
                action: None,
                detail: None,
                sticky: false,
            });
            return;
        }
        if self.ready.is_none() {
            return;
        }
        if ports.has_unsaved_work() {
            ports.open_restart_dialog();
            return;
        }
        self.finish_restart(false, ports);
    }

    /// Installs the staged update and restarts with `discard`, dropping cache if install fails.
    pub fn finish_restart<P: UpdaterPorts<Update = U>>(&mut self, discard: bool, ports: &mut P) {
        if ports.write_in_progress() {
            ports.notify(UpdateNotice {
                text: WRITE_RUNNING_TEXT.into(),
                error: true,
                action: None,
                detail: None,
                sticky: false,
            });
            return;
        }
        let Some((_ver, update)) = self.ready.take() else {
            return;
        };
        match ports.install(&update) {
            Ok(()) => {
                ports.close(update);
                if let Err(detail) = ports.restart_app(discard) {
                    self.phase = UpdatePhase::Error;
                    ports.notify(UpdateNotice {
                        text: "Could not restart to apply update".into(),
                        error: true,
                        action: None,
                        detail: Some(detail),
                        sticky: false,
                    });
                }
            }
            Err(detail) => {
                ports.close(update);
                self.announced_version = None;
                self.phase = UpdatePhase::Error;
                ports.notify(UpdateNotice {
                    text: "Could not install update".into(),
                    error: true,
                    action: None,
                    detail: Some(detail),
                    sticky: false,
                });
            }
        }
    }
}
