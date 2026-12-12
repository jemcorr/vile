//! Async work: dialogs, device I/O and export, and their results.

use std::path::PathBuf;

use vile_session::{DeviceDto, Session, ViewModel};

use super::{AppModel, Applying, DevicePicker, DeviceReadKind, Effect, Job, PickerMode};
use crate::apply_view::find_keyboard;

impl AppModel {
    /// Opens the file dialog (`open`).
    pub(super) fn open(&mut self, discard: bool, out: &mut Vec<Effect>) {
        self.begin_busy(out);
        let request = self.job(Job::Open { discard });
        out.push(Effect::PickOpenPath { request });
    }

    pub(super) fn on_open_picked(
        &mut self,
        request: u64,
        path: Option<PathBuf>,
        out: &mut Vec<Effect>,
    ) {
        let Some(Job::Open { discard }) = self.jobs.remove(&request) else {
            return;
        };
        if let Some(path) = path {
            let dirty = self.view.as_ref().is_some_and(|v| v.dirty);
            let result = if dirty && !discard {
                Err("Save or discard changes before opening a file".to_string())
            } else {
                self.session.open_path(&path)
            };
            match result {
                Ok(view) => {
                    let shown = view.path.clone().unwrap_or_default();
                    self.reset_document();
                    self.set_view(Some(view));
                    self.say(format!("Opened {shown}"), out);
                    self.refresh_geometry(out);
                }
                Err(e) => self.fail(e, out),
            }
        }
        self.end_busy(out);
    }

    pub(super) fn on_save_picked(
        &mut self,
        request: u64,
        path: Option<PathBuf>,
        out: &mut Vec<Effect>,
    ) {
        let Some(Job::SaveAs {
            revision,
            generation,
        }) = self.jobs.remove(&request)
        else {
            return;
        };
        self.end_busy(out);
        let result = match path {
            Some(path) if self.sheets.review.is_some() => self
                .check_file_dialog_document(revision, generation)
                .and_then(|()| self.session.save_as(&path))
                .map(Some),
            _ => Ok(None),
        };
        self.finish_save(result, out);
    }

    /// Verifies that a completed file dialog still refers to the document snapshot it opened for.
    pub fn check_file_dialog_document(&self, revision: u64, generation: u64) -> Result<(), String> {
        if self.ui.generation != generation || self.view.is_none() {
            return Err("The open document changed while the file dialog was open".into());
        }
        self.session.check_revision(revision)
    }

    pub(super) fn on_exported(
        &mut self,
        request: u64,
        result: Result<Option<(String, usize)>, String>,
        out: &mut Vec<Effect>,
    ) {
        let Some(Job::Export) = self.jobs.remove(&request) else {
            return;
        };
        match result {
            Ok(Some((path, n))) => {
                let noun = if n == 1 { "layer" } else { "layers" };
                self.say(format!("Exported {n} {noun} to {path}"), out);
            }
            Ok(None) => self.say("PNG export canceled", out),
            Err(e) => self.fail(e, out),
        }
        self.end_busy(out);
    }

    /// Opens the keyboard picker and asks for the device list.
    pub(super) fn open_picker(&mut self, mode: PickerMode, discard: bool, out: &mut Vec<Effect>) {
        self.open_picker_with(mode, discard, String::new(), out);
    }

    fn open_picker_with(
        &mut self,
        mode: PickerMode,
        discard: bool,
        error: String,
        out: &mut Vec<Effect>,
    ) {
        self.sheets.picker = Some(DevicePicker {
            mode,
            discard,
            error,
            devices: None,
        });
        let request = self.job(Job::PickerList);
        out.push(Effect::ListDevices { request });
    }

    pub(super) fn on_devices_listed(
        &mut self,
        request: u64,
        result: Result<Vec<DeviceDto>, String>,
        out: &mut Vec<Effect>,
    ) {
        let uid = self.view.as_ref().map(|v| v.uid.clone());
        match self.jobs.remove(&request) {
            Some(Job::PickerList) => {
                if let Some(p) = &mut self.sheets.picker {
                    p.devices = Some(result);
                }
            }
            Some(Job::WriteTo { path }) => {
                self.end_busy(out);
                match result {
                    Ok(devices) => match find_keyboard(&devices, &path, uid.as_deref()) {
                        Some(d) => self.sheets.applying = Some(applying_of(d)),
                        None => self.open_picker(PickerMode::Apply, false, out),
                    },
                    Err(e) => self.open_picker_with(PickerMode::Apply, false, e, out),
                }
            }
            Some(Job::AfterApplyList { path, name }) => match result {
                Ok(devices) => match find_keyboard(&devices, &path, uid.as_deref()) {
                    None => {
                        self.end_busy(out);
                        self.open_picker(PickerMode::Compare, false, out);
                    }
                    Some(d) => {
                        let request = self.job(Job::AfterApplyRead { name });
                        out.push(Effect::ReadDevice {
                            request,
                            path: d.path.clone(),
                            kind: DeviceReadKind::Compare,
                        });
                    }
                },
                Err(e) => {
                    self.end_busy(out);
                    self.fail(format!("Could not read {name} again: {e}"), out);
                }
            },
            _ => {}
        }
    }

    /// A pick in the keyboard picker (`readKeyboard`).
    pub(super) fn read_keyboard(&mut self, device: &DeviceDto, out: &mut Vec<Effect>) {
        let Some(picker) = &self.sheets.picker else {
            return;
        };
        if self.busy() {
            return;
        }
        let (mode, discard) = (picker.mode, picker.discard);
        let name = device_name(device);
        if mode == PickerMode::Apply {
            self.sheets.picker = None;
            self.sheets.applying = Some(Applying {
                path: device.path.clone(),
                name,
            });
            return;
        }
        self.begin_busy(out);
        let (job, kind) = if mode == PickerMode::Open {
            (
                Job::ReadOpen { name, discard },
                DeviceReadKind::Open { discard },
            )
        } else {
            (Job::ReadCompare { name }, DeviceReadKind::Compare)
        };
        let request = self.job(job);
        out.push(Effect::ReadDevice {
            request,
            path: device.path.clone(),
            kind,
        });
    }

    /// Opens the write sheet for the keyboard at `path` (`writeTo`).
    pub(super) fn write_to(&mut self, path: Option<String>, out: &mut Vec<Effect>) {
        let Some(path) = path else {
            self.open_picker(PickerMode::Apply, false, out);
            return;
        };
        self.begin_busy(out);
        let request = self.job(Job::WriteTo { path });
        out.push(Effect::ListDevices { request });
    }

    /// After a write, read the keyboard again (`afterApply`).
    pub(super) fn after_apply(&mut self, out: &mut Vec<Effect>) {
        let Some(Applying { path, name }) = self.sheets.applying.take() else {
            return;
        };
        self.begin_busy(out);
        let request = self.job(Job::AfterApplyList { path, name });
        out.push(Effect::ListDevices { request });
    }

    /// Finishes [`Effect::ReadDevice`]. The view read the keyboard off-thread; `run` hands the read
    /// to the session (`open_device_read` or `compare_device_read` by the effect's kind) or
    /// returns the read error. The model checks the discard guard first and owns every message.
    pub fn on_device_read(
        &mut self,
        request: u64,
        run: impl FnOnce(&mut Session) -> Result<ViewModel, String>,
    ) -> Vec<Effect> {
        let before = self.menu_snapshot();
        let mut out = Vec::new();
        let Some(job) = self.jobs.remove(&request) else {
            return out;
        };
        let dirty = self.view.as_ref().is_some_and(|v| v.dirty);
        match job {
            Job::ReadOpen { name, discard } => {
                let result = if dirty && !discard {
                    Err("Save or discard the pending changes before opening a keyboard".into())
                } else {
                    run(&mut self.session)
                };
                match result {
                    Ok(view) => {
                        self.reset_document();
                        self.set_view(Some(view));
                        self.say(format!("Read {name}. Nothing was written to it."), &mut out);
                        self.sheets.picker = None;
                    }
                    Err(e) => self.picker_error(e),
                }
            }
            Job::ReadCompare { name } => match run(&mut self.session) {
                Ok(view) => {
                    self.set_view(Some(view));
                    self.say(
                        format!("Compared with {name}. Nothing was written to it."),
                        &mut out,
                    );
                    self.sheets.picker = None;
                }
                Err(e) => self.picker_error(e),
            },
            Job::AfterApplyRead { name } => match run(&mut self.session) {
                Ok(view) => {
                    self.set_view(Some(view));
                    self.say(format!("Read {name} again after the write."), &mut out);
                }
                Err(e) => self.fail(format!("Could not read {name} again: {e}"), &mut out),
            },
            other => {
                self.jobs.insert(request, other);
                return out;
            }
        }
        self.end_busy(&mut out);
        if self.menu_snapshot() != before {
            out.push(Effect::RefreshMenu);
        }
        out
    }

    /// Finishes [`Effect::RefreshDefinition`]. `run` attaches the fetched board to the session
    /// (`Session::attach_board`) or returns the error. A failure shows in the toast with its detail.
    pub fn on_definition_refreshed(
        &mut self,
        request: u64,
        run: impl FnOnce(&mut Session) -> Result<ViewModel, String>,
    ) -> Vec<Effect> {
        let mut out = Vec::new();
        if self.jobs.remove(&request) != Some(Job::Refresh) {
            return out;
        }
        match run(&mut self.session) {
            Ok(view) => self.set_view(Some(view)),
            Err(e) => {
                self.notify_into(
                    "Keyboard definition not refreshed".into(),
                    true,
                    None,
                    e,
                    false,
                    &mut out,
                );
            }
        }
        out
    }

    /// Re-lists devices while the keyboard picker is open and idle.
    pub(super) fn refresh_picker(&mut self, out: &mut Vec<Effect>) {
        if self.busy() {
            return;
        }
        let Some(p) = &mut self.sheets.picker else {
            return;
        };
        if p.devices.is_none() {
            return;
        }
        p.devices = None;
        let request = self.job(Job::PickerList);
        out.push(Effect::ListDevices { request });
    }

    fn picker_error(&mut self, e: String) {
        if let Some(p) = &mut self.sheets.picker {
            p.error = e;
        }
    }
}

fn device_name(d: &DeviceDto) -> String {
    d.product
        .clone()
        .filter(|p| !p.is_empty())
        .unwrap_or_else(|| "the keyboard".into())
}

fn applying_of(d: &DeviceDto) -> Applying {
    Applying {
        path: d.path.clone(),
        name: device_name(d),
    }
}
