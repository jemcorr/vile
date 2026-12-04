#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod layer_export;

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use tauri::utils::config::BundleType;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_dialog::DialogExt;
use vile_apply::{ApplyError, ErrorKind, Progress, Review, Section, Target, UnlockMode, Verdict};
use vile_session::{
    DeviceDto, KeycodeView, MacroActionDto, MacroUsage, OpDto, SearchHitDto, Session, ViewModel,
};

/// The single editing session, shared by all commands.
struct AppState(Mutex<Session>);

fn with_session<T>(
    state: &State<'_, AppState>,
    f: impl FnOnce(&mut Session) -> Result<T, String>,
) -> Result<T, String> {
    let mut session = state
        .0
        .lock()
        .map_err(|_| "internal error: the session lock is poisoned".to_string())?;
    f(&mut session)
}

#[tauri::command]
fn get_view(state: State<'_, AppState>) -> Result<Option<ViewModel>, String> {
    with_session(&state, |s| Ok(s.view()))
}

#[tauri::command]
fn open_path(
    state: State<'_, AppState>,
    path: String,
    revision: u64,
    discard: bool,
) -> Result<ViewModel, String> {
    with_session(&state, |s| {
        s.check_revision(revision)?;
        if s.view().is_some_and(|v| v.dirty) && !discard {
            return Err("Save or discard the pending changes before opening a file".into());
        }
        s.open_path(&PathBuf::from(path))
    })
}

// Dialogs block, so these commands are async: Tauri runs them off the main thread.
#[tauri::command]
async fn open_dialog(
    app: AppHandle,
    state: State<'_, AppState>,
    revision: u64,
    discard: bool,
) -> Result<Option<ViewModel>, String> {
    with_session(&state, |s| {
        s.check_revision(revision)?;
        if s.view().is_some_and(|v| v.dirty) && !discard {
            Err("Save or discard changes before opening a file".into())
        } else {
            Ok(())
        }
    })?;
    let picked = app
        .dialog()
        .file()
        .add_filter("Vial layout", &["vil"])
        .blocking_pick_file();
    let Some(file) = picked else {
        return Ok(None);
    };
    let path = file.into_path().map_err(|e| e.to_string())?;
    with_session(&state, |s| {
        s.check_revision(revision)?;
        s.open_path(&path)
    })
    .map(Some)
}

#[tauri::command]
fn save(state: State<'_, AppState>, revision: u64) -> Result<ViewModel, String> {
    with_session(&state, |s| {
        s.check_revision(revision)?;
        s.save()
    })
}

#[tauri::command]
async fn save_as_dialog(
    app: AppHandle,
    state: State<'_, AppState>,
    revision: u64,
) -> Result<Option<ViewModel>, String> {
    with_session(&state, |s| s.check_revision(revision))?;
    let picked = app
        .dialog()
        .file()
        .add_filter("Vial layout", &["vil"])
        .set_file_name("layout.vil")
        .blocking_save_file();
    let Some(file) = picked else {
        return Ok(None);
    };
    let path = file.into_path().map_err(|e| e.to_string())?;
    with_session(&state, |s| {
        s.check_revision(revision)?;
        s.save_as(&path)
    })
    .map(Some)
}

#[tauri::command]
async fn export_layers_dialog(
    app: AppHandle,
    state: State<'_, AppState>,
    revision: u64,
    png: Vec<u8>,
) -> Result<Option<String>, String> {
    layer_export::validate_png(&png)?;
    let filename = with_session(&state, |s| {
        s.check_revision(revision)?;
        let view = s.view().ok_or_else(|| "Open a layout first".to_string())?;
        let stem = view
            .path
            .as_deref()
            .and_then(|path| std::path::Path::new(path).file_stem())
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_else(|| "layout".into());
        Ok(format!("{stem}-layers.png"))
    })?;
    let picked = app
        .dialog()
        .file()
        .add_filter("PNG image", &["png"])
        .set_file_name(filename)
        .blocking_save_file();
    let Some(file) = picked else {
        return Ok(None);
    };
    let path = file.into_path().map_err(|e| e.to_string())?;
    with_session(&state, |s| {
        s.check_revision(revision)?;
        let view = s.view().ok_or_else(|| "Open a layout first".to_string())?;
        layer_export::write_png(&path, view.path.as_deref().map(std::path::Path::new), &png)
    })?;
    Ok(Some(path.to_string_lossy().into_owned()))
}

#[tauri::command]
fn apply_op(state: State<'_, AppState>, op: OpDto, revision: u64) -> Result<ViewModel, String> {
    with_session(&state, |s| s.apply_op_at(revision, op))
}

#[tauri::command]
fn undo(state: State<'_, AppState>, revision: u64) -> Result<ViewModel, String> {
    with_session(&state, |s| {
        s.check_revision(revision)?;
        s.undo()
    })
}

#[tauri::command]
fn redo(state: State<'_, AppState>, revision: u64) -> Result<ViewModel, String> {
    with_session(&state, |s| {
        s.check_revision(revision)?;
        s.redo()
    })
}

#[tauri::command]
fn search_keycodes(
    state: State<'_, AppState>,
    query: String,
    limit: usize,
) -> Result<Vec<SearchHitDto>, String> {
    with_session(&state, |s| Ok(s.search_keycodes(&query, limit)))
}

#[tauri::command]
fn resolve_keycode(state: State<'_, AppState>, text: String) -> Result<String, String> {
    with_session(&state, |s| s.resolve_keycode(&text))
}

#[tauri::command]
fn set_diff_base(
    state: State<'_, AppState>,
    base: String,
    revision: u64,
) -> Result<ViewModel, String> {
    with_session(&state, |s| {
        s.check_revision(revision)?;
        s.set_diff_base(&base)
    })
}

#[tauri::command]
fn keycode_view(state: State<'_, AppState>, text: String) -> Result<KeycodeView, String> {
    with_session(&state, |s| s.keycode_view(&text))
}
#[tauri::command]
fn compose_keycode(
    state: State<'_, AppState>,
    parts: vile_core::KeyParts,
) -> Result<KeycodeView, String> {
    with_session(&state, |s| s.compose_keycode(parts))
}
#[tauri::command]
fn macro_usage(
    state: State<'_, AppState>,
    actions: Vec<MacroActionDto>,
) -> Result<MacroUsage, String> {
    with_session(&state, |s| s.macro_usage(&actions))
}
#[tauri::command]
fn close_window(
    window: tauri::Window,
    state: State<'_, AppState>,
    revision: u64,
) -> Result<(), String> {
    with_session(&state, |s| s.check_revision(revision))?;
    window.destroy().map_err(|e| e.to_string())
}

#[tauri::command]
async fn refresh_definition(
    state: State<'_, AppState>,
    revision: u64,
) -> Result<ViewModel, String> {
    let (doc, directory) = with_session(&state, |s| {
        s.check_revision(revision)?;
        Ok((s.document()?.clone(), s.cache_dir().map(PathBuf::from)))
    })?;
    let cache = tauri::async_runtime::spawn_blocking(move || {
        vile_device::worker::refresh_definition(doc.clone()).map(|cache| (cache, doc))
    })
    .await
    .map_err(|e| e.to_string())??;
    with_session(&state, |s| {
        s.check_revision(revision)?;
        let (cache, doc) = cache;
        let board = cache.board(&doc)?;
        if let Some(directory) = directory {
            cache.save(&directory, &doc)?;
        }
        s.attach_board(board, cache.macro_capacity)
    })
}

/// Lists every Vial interface. Each receives one keyboard-id request.
#[tauri::command]
async fn list_devices() -> Result<Vec<DeviceDto>, String> {
    let devices = tauri::async_runtime::spawn_blocking(vile_device::worker::list)
        .await
        .map_err(|e| e.to_string())??;
    Ok(devices.iter().map(DeviceDto::from).collect())
}

/// Reads the listed keyboard at `path` and opens it with no file. Unsaved
/// changes stop the open unless the user chose to discard them.
#[tauri::command]
async fn open_device(
    state: State<'_, AppState>,
    path: String,
    revision: u64,
    discard: bool,
) -> Result<ViewModel, String> {
    with_session(&state, |s| {
        s.check_revision(revision)?;
        if s.view().is_some_and(|v| v.dirty) && !discard {
            return Err("Save or discard the pending changes before opening a keyboard".into());
        }
        Ok(())
    })?;
    let read = tauri::async_runtime::spawn_blocking(move || vile_device::worker::read(path))
        .await
        .map_err(|e| e.to_string())??;
    with_session(&state, |s| {
        s.check_revision(revision)?;
        s.open_device_read(read)
    })
}

/// Reads the listed keyboard at `path` and compares the open document with
/// it. The document and its file are not changed.
#[tauri::command]
async fn compare_device(
    state: State<'_, AppState>,
    path: String,
    revision: u64,
) -> Result<ViewModel, String> {
    with_session(&state, |s| {
        s.check_revision(revision)?;
        s.document().map(|_| ())
    })?;
    let read = tauri::async_runtime::spawn_blocking(move || vile_device::worker::read(path))
        .await
        .map_err(|e| e.to_string())??;
    with_session(&state, |s| {
        s.check_revision(revision)?;
        s.compare_device_read(read)
    })
}

/// The open layout and its name in messages, if `revision` is current.
fn staged_layout(
    state: &State<'_, AppState>,
    revision: u64,
) -> Result<(vile_core::Document, String), ApplyError> {
    let refused = |m: String| ApplyError::new(ErrorKind::Changed, m);
    with_session(state, |s| {
        s.check_revision(revision)?;
        let label = s
            .view()
            .and_then(|v| v.path)
            .and_then(|p| {
                Path::new(&p)
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
            })
            .unwrap_or_else(|| "the open layout".into());
        Ok((s.document()?.clone(), label))
    })
    .map_err(refused)
}

/// What the app asks the shared apply flow to write: the chosen sections
/// of the open layout, unlocking only when a step needs it.
fn apply_request(
    path: String,
    doc: vile_core::Document,
    label: String,
    sections: Option<Vec<Section>>,
) -> vile_apply::Request {
    let sections = sections.unwrap_or_else(|| Section::present_in(&doc));
    vile_apply::Request {
        path: Some(path),
        target: Target::Document {
            doc: Box::new(doc),
            label,
            sections,
        },
        unlock: UnlockMode::Auto,
    }
}

/// Reviews writing the open layout to the keyboard at `path`: reads it
/// twice and plans, and sends no write. `sections` defaults to every
/// section the layout holds.
#[tauri::command]
async fn apply_review(
    state: State<'_, AppState>,
    path: String,
    sections: Option<Vec<Section>>,
    revision: u64,
) -> Result<Review, ApplyError> {
    let (doc, label) = staged_layout(&state, revision)?;
    let request = apply_request(path, doc, label, sections);
    tauri::async_runtime::spawn_blocking(move || vile_apply::review_on_worker(request))
        .await
        .map_err(|e| ApplyError::new(ErrorKind::Device, e.to_string()))?
}

/// A new journal directory under the app data dir, one per apply.
fn journal_dir(app: &AppHandle) -> Result<PathBuf, ApplyError> {
    let root = app
        .path()
        .app_data_dir()
        .map_err(|e| ApplyError::new(ErrorKind::Journal, e.to_string()))?
        .join("journals");
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    let mut dir = root.join(format!("apply-{stamp}"));
    let mut n = 1;
    while dir.exists() {
        dir = root.join(format!("apply-{stamp}-{n}"));
        n += 1;
    }
    Ok(dir)
}

/// Reviews again and writes the plan if its digest is still `digest`.
/// Emits `apply-progress` events while it runs. Returns the verdict after
/// the full read; a stopped or unsynchronized write is a verdict, not an
/// error.
#[tauri::command]
async fn apply_approve(
    app: AppHandle,
    state: State<'_, AppState>,
    path: String,
    sections: Option<Vec<Section>>,
    digest: String,
    revision: u64,
) -> Result<Verdict, ApplyError> {
    let (doc, label) = staged_layout(&state, revision)?;
    let request = apply_request(path, doc, label, sections);
    let journal = journal_dir(&app)?;
    let emitter = app.clone();
    let progress = Box::new(move |event: Progress| {
        let _ = emitter.emit("apply-progress", event);
    });
    tauri::async_runtime::spawn_blocking(move || {
        vile_apply::approve_on_worker(request, digest, journal, progress)
    })
    .await
    .map_err(|e| ApplyError::new(ErrorKind::Device, e.to_string()))?
}

fn smoke_enabled() -> bool {
    std::env::var("VILE_SMOKE_TEST").as_deref() == Ok("1")
}

/// The web view calls this once after its first render. In smoke-test mode the
/// app prints what it rendered and exits, so a script can check the whole stack.
#[tauri::command]
fn smoke_report(rendered_keys: u32, layer_count: u32, board_name: String) {
    if smoke_enabled() {
        println!(
            "SMOKE rendered_keys={rendered_keys} layer_count={layer_count} board={board_name}"
        );
        std::process::exit(0);
    }
}

/// Reason shown when this copy of vile cannot install updates on its platform.
const UNSUPPORTED_REASON: &str = "This copy of vile cannot update itself";

/// Reports why this copy cannot install updates, or succeeds when it can.
#[tauri::command]
fn update_support() -> Result<(), String> {
    if cfg!(debug_assertions) {
        return Err("Development builds do not update".into());
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let bundle = tauri::utils::platform::bundle_type();
    let appimage = std::env::var_os("APPIMAGE").is_some();
    let reason = if cfg!(target_os = "macos") {
        macos_update_reason(&exe)
    } else if cfg!(target_os = "linux") {
        linux_update_reason(bundle, appimage)
    } else if cfg!(target_os = "windows") {
        windows_update_reason(bundle)
    } else {
        Some(UNSUPPORTED_REASON)
    };
    reason.map_or(Ok(()), |reason| Err(reason.into()))
}

// Only a copy inside an app bundle may replace itself. A binary in target/
// would overwrite the build output, and a translocated app is read-only.
fn macos_update_reason(exe: &Path) -> Option<&'static str> {
    let in_bundle = exe.parent().is_some_and(|dir| {
        dir.file_name() == Some(OsStr::new("MacOS"))
            && dir.parent().is_some_and(|contents| {
                contents.file_name() == Some(OsStr::new("Contents"))
                    && contents.parent().and_then(Path::extension) == Some(OsStr::new("app"))
            })
    });
    if !in_bundle {
        Some("This copy of vile is not an app bundle")
    } else if exe.to_string_lossy().contains("/AppTranslocation/") {
        Some("Move vile to the Applications folder to get updates")
    } else {
        None
    }
}

fn linux_update_reason(bundle: Option<BundleType>, appimage: bool) -> Option<&'static str> {
    match bundle {
        Some(BundleType::Deb) => None,
        Some(BundleType::AppImage) if appimage => None,
        _ => Some(UNSUPPORTED_REASON),
    }
}

fn windows_update_reason(bundle: Option<BundleType>) -> Option<&'static str> {
    match bundle {
        Some(BundleType::Nsis) => None,
        _ => Some(UNSUPPORTED_REASON),
    }
}

/// Restarts vile so an installed update takes effect. Unsaved changes stop the
/// restart unless the user chose to discard them.
#[tauri::command]
fn restart_app(
    app: AppHandle,
    state: State<'_, AppState>,
    revision: u64,
    discard: bool,
) -> Result<(), String> {
    with_session(&state, |s| {
        s.check_revision(revision)?;
        if s.view().is_some_and(|v| v.dirty) && !discard {
            return Err("Save or discard changes before restarting".into());
        }
        Ok(())
    })?;
    app.request_restart();
    Ok(())
}

fn main() {
    if smoke_enabled() {
        std::thread::spawn(|| {
            std::thread::sleep(Duration::from_secs(30));
            println!("SMOKE TIMEOUT");
            std::process::exit(2);
        });
    }
    // VILE_SIM must never fall through to a real keyboard: without the sim
    // feature every device job reports the refusal.
    if vile_apply::backend::sim_requested() {
        let _ = vile_device::worker::install(Box::new(vile_apply::backend::from_env));
    }
    let mut session = Session::new();
    if let Some(arg) = std::env::args().nth(1)
        && let Err(e) = session.open_path(&PathBuf::from(&arg))
    {
        eprintln!("vile: cannot open {arg}: {e}");
    }
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(AppState(Mutex::new(session)))
        .setup(|app| {
            let directory = if smoke_enabled() {
                std::env::var_os("VILE_SMOKE_CACHE_DIR")
                    .map(PathBuf::from)
                    .ok_or_else(|| "smoke cache is not configured".to_string())
            } else {
                app.path()
                    .app_data_dir()
                    .map(|dir| dir.join("definitions"))
                    .map_err(|e| e.to_string())
            };
            if let Ok(directory) = directory {
                let state = app.state::<AppState>();
                if let Ok(mut session) = state.0.lock() {
                    session.set_cache_dir(directory);
                }
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.emit("request-close", ());
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_view,
            open_path,
            open_dialog,
            save,
            save_as_dialog,
            export_layers_dialog,
            apply_op,
            undo,
            redo,
            search_keycodes,
            resolve_keycode,
            set_diff_base,
            keycode_view,
            compose_keycode,
            macro_usage,
            close_window,
            refresh_definition,
            list_devices,
            open_device,
            compare_device,
            apply_review,
            apply_approve,
            smoke_report,
            update_support,
            restart_app
        ])
        .build(tauri::generate_context!())
        .expect("error while building vile");
    app.run(|handle, event| {
        // A restart must not ask the web view to confirm a close.
        if let tauri::RunEvent::ExitRequested { code, api, .. } = event
            && code != Some(tauri::RESTART_EXIT_CODE)
            && !handle.webview_windows().is_empty()
        {
            api.prevent_exit();
            let _ = handle.emit("request-close", ());
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_bundle_copy_can_update() {
        let exe = Path::new("/Applications/vile.app/Contents/MacOS/vile-app");
        assert_eq!(macos_update_reason(exe), None);
    }

    #[test]
    fn translocated_copy_asks_for_the_applications_folder() {
        let exe = Path::new(
            "/private/var/folders/x1/T/AppTranslocation/3F2A/d/vile.app/Contents/MacOS/vile-app",
        );
        assert_eq!(
            macos_update_reason(exe),
            Some("Move vile to the Applications folder to get updates")
        );
    }

    #[test]
    fn bare_build_binary_is_not_a_bundle() {
        let exe = Path::new("/Users/me/git/vile/target/release/vile-app");
        assert_eq!(
            macos_update_reason(exe),
            Some("This copy of vile is not an app bundle")
        );
    }

    #[test]
    fn deb_and_appimage_copies_can_update() {
        assert_eq!(linux_update_reason(Some(BundleType::Deb), false), None);
        assert_eq!(linux_update_reason(Some(BundleType::AppImage), true), None);
    }

    #[test]
    fn appimage_without_its_env_and_unbundled_copies_cannot_update() {
        assert_eq!(
            linux_update_reason(Some(BundleType::AppImage), false),
            Some(UNSUPPORTED_REASON)
        );
        assert_eq!(linux_update_reason(None, false), Some(UNSUPPORTED_REASON));
    }

    #[test]
    fn only_the_nsis_installer_copy_can_update_on_windows() {
        assert_eq!(windows_update_reason(Some(BundleType::Nsis)), None);
        assert_eq!(
            windows_update_reason(Some(BundleType::Msi)),
            Some(UNSUPPORTED_REASON)
        );
    }
}
