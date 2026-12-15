//! `AppModel` tests ported from `App.test.ts` and `lib/pending.test.ts`.

mod common;

use common::*;
use vile_app_core::app::{
    AppModel, Command, DeviceReadKind, Effect, EscapeStep, FocusTarget, Guarded, KeyTarget,
    PENDING_DELAY_MS, PendingEvent, PendingTracker, PickerMode, Timer, ToastAction, ToastRun,
    encoder_label, projected_macro_total, visible_encoder_paths,
};
use vile_app_core::changes::change_groups;
use vile_app_core::focus::RegionId;
use vile_app_core::guards::WRITE_RUNNING_TEXT;
use vile_app_core::modes::{ChangeJump, Mode, Panel};
use vile_app_core::registry::CommandId;
use vile_app_core::settings::{BoardView, BoardZoom, ThemeMode};
use vile_core::KeyPartsPatch;
use vile_session::{
    DeviceDto, DiffLineDto, KeyRefDto, KeyboardDto, KeycodeView, MacroActionDto, MacroDto, Session,
    ViewModel,
};

fn macro_draft(m: &mut vile_app_core::app::AppModel) {
    m.dispatch(Command::Draft {
        editor: "macros".into(),
        on: true,
        macro_index: Some(0),
    });
}

fn corne_device(path: &str) -> DeviceDto {
    DeviceDto {
        path: path.into(),
        vendor_id: 0x4653,
        product_id: 0x0004,
        product: Some("Corne v4".into()),
        serial: Some("vial:f64c2b3c-1".into()),
        uid: Some("9007199254740993".into()),
        vial_protocol: Some(6),
        error: None,
    }
}

/// Not in vitest (the fake `api` hides the session): a board edit and its undo and redo through the real session.
#[test]
fn delete_clears_the_selected_key_and_undo_redo_restore_it() {
    let mut m = corne();
    let (i, first) = bound_key(&m);
    let before = m.view().unwrap().layers[0][i].wire.clone();
    m.dispatch(Command::ClickKey {
        id: first.clone(),
        toggle: false,
    });
    assert_eq!(m.ui.selection, vec![first.clone()]);
    press(&mut m, key("Delete"));
    assert_eq!(m.view().unwrap().layers[0][i].wire, "KC_NO");
    assert_eq!(message(&m), "Updated");
    assert!(m.view().unwrap().dirty);
    press(&mut m, cmd("z"));
    assert_eq!(m.view().unwrap().layers[0][i].wire, before);
    m.dispatch(Command::Run(CommandId::Redo));
    assert_eq!(m.view().unwrap().layers[0][i].wire, "KC_NO");
}

/// vitest: App.test.ts "board edits during a macro draft > holds Delete, paste, cut, the context menu, layer and swap commands"
#[test]
fn macro_draft_holds_board_edits() {
    let mut m = corne();
    let first = m.view().unwrap().board.as_ref().unwrap().keys[0].id.clone();
    let revision = m.view().unwrap().revision;
    macro_draft(&mut m);
    m.ui.selection = vec![first.clone()];
    press(&mut m, key("Delete"));
    press(&mut m, cmd("v"));
    press(&mut m, cmd("x"));
    assert_eq!(m.view().unwrap().revision, revision);
    assert_eq!(message(&m), "Apply or revert the macro draft first");
    assert_eq!(m.ui.selection, vec![first.clone()]);
    m.dispatch(Command::MenuKey(first));
    m.dispatch(Command::Run(CommandId::ClearKeys));
    m.dispatch(Command::Run(CommandId::ClearLayer));
    m.dispatch(Command::Run(CommandId::SwapKeys));
    assert_eq!(m.ui.swap_mark, None);
    assert_eq!(m.view().unwrap().revision, revision);
    assert!(m.has_drafts());
}

/// vitest: App.test.ts "desktop editing workflow > requires diff review before saving"
#[test]
fn save_requires_review() {
    let mut m = corne();
    let (_, first) = bound_key(&m);
    m.dispatch(Command::ClickKey {
        id: first,
        toggle: false,
    });
    press(&mut m, key("Delete"));
    let fx = m.dispatch(Command::Run(CommandId::Save));
    assert!(fx.contains(&Effect::Focus(FocusTarget::ReviewPrimary)));
    assert!(m.sheets.review.is_some());
    assert!(m.view().unwrap().dirty, "nothing saved before the review");
    m.dispatch(Command::ConfirmSave);
    assert!(m.sheets.review.is_none());
    assert!(!m.view().unwrap().dirty);
    assert!(message(&m).starts_with("Saved "));
}

/// vitest: App.test.ts "desktop editing workflow > makes a completed board background click clear the same targets as Escape"
#[test]
fn escape_ladder_order() {
    let mut m = corne();
    let first = m.view().unwrap().board.as_ref().unwrap().keys[0].id.clone();
    m.dispatch(Command::ClickKey {
        id: first.clone(),
        toggle: false,
    });
    m.sheets.board_menu = true;
    m.sheets.keycode_picker_open = true;
    m.ui.mode = Mode::Palette;
    m.sheets.showing_shortcuts = true;
    m.regions
        .set_visible(&[RegionId::Toolbar, RegionId::Board, RegionId::Inspector]);
    m.regions.focus(RegionId::Inspector);
    let order = [
        EscapeStep::CloseBoardMenu,
        EscapeStep::LeaveToKeycodePicker,
        EscapeStep::DismissTransient,
        EscapeStep::CloseShortcuts,
        EscapeStep::FocusMain,
        EscapeStep::ClearSelection,
    ];
    for want in order {
        assert_eq!(m.escape_step(KeyTarget::Board), want);
        if want == EscapeStep::LeaveToKeycodePicker {
            m.dispatch(Command::KeycodePicker(false));
        } else {
            press(&mut m, key("Escape"));
        }
    }
    assert!(m.ui.selection.is_empty());
    assert_eq!(m.ui.cursor, "");
    assert_eq!(m.escape_step(KeyTarget::Text), EscapeStep::Ignore);
    // A blank click clears the same targets.
    m.dispatch(Command::ClickKey {
        id: first,
        toggle: false,
    });
    m.dispatch(Command::BlankClick);
    assert!(m.ui.selection.is_empty());
}

/// vitest: App.test.ts "regions > Ctrl+Tab moves from the board key to the inspector"
#[test]
fn ctrl_tab_cycles_regions() {
    let mut m = corne();
    m.dispatch(Command::RegionsVisible(vec![
        RegionId::Toolbar,
        RegionId::Ribbon,
        RegionId::Board,
        RegionId::Inspector,
    ]));
    m.dispatch(Command::FocusIn(Some(RegionId::Board)));
    let tab = vile_app_core::registry::KeyLike {
        ctrl_key: true,
        ..key("Tab")
    };
    let fx = press(&mut m, tab);
    assert!(fx.contains(&Effect::Focus(FocusTarget::Region(RegionId::Inspector))));
}

/// vitest: App.test.ts "palette view, theme and layer commands > sets the dark theme from the palette and stores it"
#[test]
fn palette_sets_theme_and_view() {
    let mut m = corne();
    let fx = m.dispatch(Command::Run(CommandId::ThemeDark));
    assert_eq!(m.settings.theme, ThemeMode::Dark);
    assert!(fx.contains(&Effect::SaveSettings));
    assert!(fx.contains(&Effect::RefreshMenu), "theme checks changed");
    assert!(m.menu_checked(CommandId::ThemeDark));
    m.dispatch(Command::Run(CommandId::ViewMatrix));
    assert_eq!(m.settings.board_view, BoardView::Matrix);
    assert!(m.menu_checked(CommandId::ViewMatrix));
}

/// vitest: App.test.ts "desktop editing workflow > switches the comparison from the sheet"
#[test]
fn compare_with_git_outside_a_repository() {
    let mut m = corne();
    m.dispatch(Command::OpenChanges);
    m.dispatch(Command::CompareWith("git".into()));
    let toast = m.toast.clone().unwrap();
    assert!(toast.error);
    assert!(
        toast.text.contains("corne.vil is not in a Git repository"),
        "{}",
        toast.text
    );
    assert_eq!(m.view().unwrap().diff_base, "disk");
}

/// vitest: App.test.ts "keyboard reads > keeps the picker open with the reason when a read fails"
#[test]
fn keyboard_read_lists_devices_and_keeps_picker_on_failure() {
    let mut m = empty();
    let fx = m.dispatch(Command::Run(CommandId::OpenKeyboard));
    let list = request_of(&fx, |e| match e {
        Effect::ListDevices { request } => Some(*request),
        _ => None,
    });
    assert_eq!(m.sheets.picker.as_ref().unwrap().mode, PickerMode::Open);
    m.dispatch(Command::DevicesListed {
        request: list,
        result: Ok(vec![corne_device("hid:1")]),
    });
    let fx = m.dispatch(Command::PickDevice(corne_device("hid:1")));
    let read = request_of(&fx, |e| match e {
        Effect::ReadDevice {
            request,
            path,
            kind: DeviceReadKind::Open { discard: false },
        } if path == "hid:1" => Some(*request),
        _ => None,
    });
    assert!(m.busy());
    m.on_device_read(read, |_| {
        Err("Reading Corne v4 failed: the keyboard disconnected (request KeymapBuffer)".into())
    });
    let picker = m.sheets.picker.as_ref().unwrap();
    assert!(picker.error.contains("the keyboard disconnected"));
    assert_eq!(picker.devices.as_ref().unwrap().as_ref().unwrap().len(), 1);
    assert!(m.view().is_none());
    assert!(!m.busy());
}

/// vitest: App.test.ts "keyboard reads > asks before replacing unsaved changes with a keyboard read"
#[test]
fn unsaved_guard_before_keyboard_read() {
    let mut m = corne();
    m.dispatch(Command::ClickKey {
        id: bound_key(&m).1,
        toggle: false,
    });
    press(&mut m, key("Delete"));
    let fx = m.dispatch(Command::Run(CommandId::OpenKeyboard));
    assert!(m.sheets.picker.is_none());
    assert_eq!(m.sheets.unsaved, Some(Guarded::OpenKeyboard));
    assert!(!fx.iter().any(|e| matches!(e, Effect::ListDevices { .. })));
    m.dispatch(Command::UnsavedDiscard);
    assert!(m.sheets.picker.as_ref().unwrap().discard);
}

/// vitest: App.test.ts "keyboard reads > does not close the window while a keyboard write runs"
#[test]
fn close_waits_for_a_write() {
    let mut m = corne();
    let token = m.write_guard().begin();
    let fx = m.dispatch(Command::RequestClose);
    assert!(!fx.contains(&Effect::CloseWindow));
    assert_eq!(message(&m), WRITE_RUNNING_TEXT);
    drop(token);
    let fx = m.dispatch(Command::RequestClose);
    assert!(fx.contains(&Effect::CloseWindow));
}

/// vitest: App.test.ts "desktop editing workflow > shows status messages in a toast that fades, and keeps failures until dismissed"
#[test]
fn toast_fades_and_failures_stay() {
    let mut m = empty();
    let fx = m.notify("Updated", false, None, "", false);
    let seq = m.toast.as_ref().unwrap().seq;
    assert_eq!(timers(&fx), vec![(Timer::Toast(seq), 3000)]);
    assert!(m.toast_visible);
    m.dispatch(Command::TimerFired(Timer::Toast(seq)));
    assert!(!m.toast_visible);
    let fx = m.notify("Disk full", true, None, "", false);
    assert!(timers(&fx).is_empty());
    assert!(m.toast_visible);
    m.dispatch(Command::DismissToast);
    assert!(!m.toast_visible);
}

/// vitest: App.test.ts "desktop editing workflow > offers a toast action that jumps to what the message names"
#[test]
fn toast_action_jumps() {
    let mut m = corne();
    let id = m.view().unwrap().board.as_ref().unwrap().keys[4].id.clone();
    let jump = ChangeJump::Keys {
        layer: 2,
        key_ids: vec![id.clone()],
    };
    let fx = m.notify(
        "Cleared macro 2",
        false,
        Some(ToastAction::Jump {
            label: "Show".into(),
            jump,
        }),
        "",
        false,
    );
    assert_eq!(timers(&fx)[0].1, 6000);
    m.dispatch(Command::ToastAction);
    assert_eq!(m.ui.layer, 2);
    assert_eq!(m.ui.selection, vec![id]);
    assert!(!m.toast_visible);
    let _ = Panel::Combos;
}

/// Not in vitest: the native menu enables commands from the same reasons as the palette.
#[test]
fn native_menu_enable_state() {
    let mut m = empty();
    assert!(m.menu_enabled(CommandId::Palette));
    assert!(m.menu_enabled(CommandId::Open));
    assert!(!m.menu_enabled(CommandId::Save));
    assert!(!m.menu_enabled(CommandId::Workspace2));
    m = corne();
    assert!(m.menu_enabled(CommandId::Save));
    assert!(!m.menu_enabled(CommandId::Undo));
    m.sheets.cleaning_journals = true;
    assert!(m.menu_blocked());
}

/// Opening and closing a modal toggles `menu_blocked()` and emits `Effect::RefreshMenu`.
#[test]
fn modal_toggle_emits_refresh_menu() {
    let mut m = corne();
    assert!(!m.menu_blocked());
    let fx = m.dispatch(Command::Menu(CommandId::Shortcuts));
    assert!(m.menu_blocked());
    assert!(fx.contains(&Effect::RefreshMenu));

    let fx = m.dispatch(Command::CloseShortcuts);
    assert!(!m.menu_blocked());
    assert!(fx.contains(&Effect::RefreshMenu));

    let fx = m.dispatch(Command::Menu(CommandId::Palette));
    assert!(m.menu_blocked());
    assert!(fx.contains(&Effect::RefreshMenu));

    let fx = m.dispatch(Command::Key {
        key: key("Escape"),
        target: KeyTarget::Control,
    });
    assert!(!m.menu_blocked());
    assert!(fx.contains(&Effect::RefreshMenu));
}

// ----- lib/pending.test.ts -----

/// A fake clock over a tracker: runs due timers and records `onPending` calls.
struct Clock {
    tracker: PendingTracker,
    now: u64,
    timers: Vec<(u64, u64)>,
    seen: Vec<bool>,
}

impl Clock {
    fn new() -> Self {
        Clock {
            tracker: PendingTracker::default(),
            now: 0,
            timers: Vec::new(),
            seen: Vec::new(),
        }
    }
    fn take(&mut self, events: Vec<PendingEvent>) {
        for e in events {
            match e {
                PendingEvent::Pending(p) => self.seen.push(p),
                PendingEvent::StartTimer { token, ms } => self.timers.push((token, self.now + ms)),
                PendingEvent::CancelTimer { token } => self.timers.retain(|(t, _)| *t != token),
            }
        }
    }
    fn start(&mut self) -> u64 {
        let (id, events) = self.tracker.start();
        self.take(events);
        id
    }
    fn finish(&mut self, id: u64) -> bool {
        let (ok, events) = self.tracker.finish(id);
        self.take(events);
        ok
    }
    fn advance(&mut self, ms: u64) {
        self.now += ms;
        let due: Vec<u64> = self
            .timers
            .iter()
            .filter(|(_, at)| *at <= self.now)
            .map(|(t, _)| *t)
            .collect();
        self.timers.retain(|(_, at)| *at > self.now);
        for token in due {
            let events = self.tracker.fire(token);
            self.take(events);
        }
    }
}

/// vitest: lib/pending.test.ts "createPendingTracker > does not show pending for a call that settles within the delay"
#[test]
fn pending_fast_call_never_shows() {
    let mut c = Clock::new();
    let id = c.start();
    c.advance(PENDING_DELAY_MS - 1);
    assert!(c.finish(id));
    c.advance(1000);
    assert!(!c.seen.contains(&true));
}

/// vitest: lib/pending.test.ts "createPendingTracker > shows pending once the call outlasts the delay"
#[test]
fn pending_shows_after_delay() {
    let mut c = Clock::new();
    let id = c.start();
    c.advance(PENDING_DELAY_MS);
    assert_eq!(c.seen, vec![true]);
    c.finish(id);
    assert_eq!(c.seen, vec![true, false]);
}

/// vitest: lib/pending.test.ts "createPendingTracker > ignores a stale reply and keeps the newer request's timer"
#[test]
fn pending_ignores_stale_reply() {
    let mut c = Clock::new();
    let first = c.start();
    c.advance(150);
    let second = c.start();
    assert!(!c.finish(first));
    assert!(c.seen.is_empty());
    c.advance(PENDING_DELAY_MS - 1);
    assert!(c.seen.is_empty());
    assert!(c.finish(second));
    assert_eq!(c.seen, vec![false]);
}

/// vitest: lib/pending.test.ts "createPendingTracker > cancel invalidates in-flight requests and hides pending"
#[test]
fn pending_cancel_hides() {
    let mut c = Clock::new();
    let id = c.start();
    c.advance(PENDING_DELAY_MS);
    let events = c.tracker.cancel();
    c.take(events);
    assert_eq!(c.seen, vec![true, false]);
    assert!(!c.finish(id));
}

/// Not in vitest: the model's "Working…" indicator follows the tracker through timer effects.
#[test]
fn model_pending_indicator_uses_timer_effects() {
    let mut m = corne();
    let fx = m.dispatch(Command::Run(CommandId::ExportPng));
    let (timer, ms) = timers(&fx)
        .into_iter()
        .find(|(t, _)| matches!(t, Timer::Pending(_)))
        .unwrap();
    assert_eq!(ms, PENDING_DELAY_MS);
    assert_eq!(message(&m), "Rendering layer PNG…");
    m.dispatch(Command::TimerFired(timer));
    assert!(m.pending_shown());
    let request = request_of(&fx, |e| match e {
        Effect::ExportLayers { request, .. } => Some(*request),
        _ => None,
    });
    m.dispatch(Command::Exported {
        request,
        result: Ok(Some(("/tmp/corne-layers.png".into(), 4))),
    });
    assert!(!m.pending_shown());
    assert_eq!(message(&m), "Exported 4 layers to /tmp/corne-layers.png");
}

/// The ids of the first two board keys.
fn two_keys(m: &AppModel) -> (String, String) {
    let keys = &m.view().unwrap().board.as_ref().unwrap().keys;
    (keys[0].id.clone(), keys[1].id.clone())
}

fn click(m: &mut AppModel, id: &str, toggle: bool) {
    m.dispatch(Command::ClickKey {
        id: id.into(),
        toggle,
    });
}

/// A picker keycode.
fn picked(code: u16, wire: &str) -> KeycodeView {
    let mut k = corne().view().unwrap().keycodes["combo[0][0]"].clone();
    k.code = code;
    k.wire = wire.into();
    k
}

/// vitest: App.test.ts "desktop editing workflow > shows the file name from a Windows path"
#[test]
fn file_name_comes_from_a_windows_path() {
    let src = temp_copy("corne.vil");
    // On Unix the backslashes are part of one file name; on Windows the real path has them.
    #[cfg(unix)]
    let windows = src.parent().unwrap().join("C:\\Users\\example\\layout.vil");
    #[cfg(not(unix))]
    let windows = src.parent().unwrap().join("layout.vil");
    std::fs::copy(&src, &windows).unwrap();
    let mut session = Session::new();
    session.open_path(&windows).unwrap();
    let m = AppModel::with_session(session, "MacIntel", Default::default());
    assert_eq!(m.file_name(), "layout.vil");
    assert!(!m.file_name().contains('\\'));
}

/// vitest: App.test.ts "desktop editing workflow > shows only definition-confirmed knob bindings and keeps unknown slots accessible"
#[test]
fn knob_bindings_follow_the_definition() {
    let mut view = corne().view().unwrap().clone();
    view.board.as_mut().unwrap().encoder_indices = Some(vec![1]);
    let paths = visible_encoder_paths(&view, 0);
    let labels: Vec<String> = paths.iter().map(|p| encoder_label(p)).collect();
    // Index 0 is counterclockwise (vial-qmk vial.c 133, 136) and listed first.
    assert_eq!(labels, ["Knob 2 counterclockwise", "Knob 2 clockwise"]);
    view.board.as_mut().unwrap().encoder_indices = None;
    let labels: Vec<String> = visible_encoder_paths(&view, 0)
        .iter()
        .map(|p| encoder_label(p))
        .collect();
    assert_eq!(labels.len(), 8);
    assert!(labels.contains(&"Knob 1 clockwise".to_string()));
}

/// vitest: App.test.ts "desktop editing workflow > hides firmware encoder bindings when a known definition selects no knobs"
#[test]
fn no_knobs_when_the_definition_selects_none() {
    let mut view = corne().view().unwrap().clone();
    view.board.as_mut().unwrap().encoder_indices = Some(vec![]);
    assert!(visible_encoder_paths(&view, 0).is_empty());
}

/// vitest: App.test.ts "desktop editing workflow > exports the complete view without changing the current layer, selection or document"
#[test]
fn export_leaves_layer_selection_and_document_alone() {
    let mut m = corne();
    let (a, _) = two_keys(&m);
    m.ui.selection = vec![a.clone()];
    let before = m.view().unwrap().clone();
    let fx = m.dispatch(Command::Run(CommandId::ExportPng));
    let request = request_of(&fx, |e| match e {
        Effect::ExportLayers { request, revision } => {
            assert_eq!(*revision, before.revision);
            Some(*request)
        }
        _ => None,
    });
    m.dispatch(Command::Exported {
        request,
        result: Ok(Some(("/test/layout-layers.png".into(), 3))),
    });
    assert_eq!(message(&m), "Exported 3 layers to /test/layout-layers.png");
    assert_eq!(m.view().unwrap(), &before);
    assert_eq!(m.ui.selection, vec![a]);
    assert_eq!(m.ui.layer, 0);
}

fn export(m: &mut AppModel, result: Result<Option<(String, usize)>, String>) {
    let fx = m.dispatch(Command::Run(CommandId::ExportPng));
    let request = request_of(&fx, |e| match e {
        Effect::ExportLayers { request, .. } => Some(*request),
        _ => None,
    });
    m.dispatch(Command::Exported { request, result });
}

/// vitest: App.test.ts "desktop editing workflow > reports a canceled or failed PNG save and allows a retry"
#[test]
fn export_cancel_and_failure_allow_a_retry() {
    let mut m = corne();
    let dirty = m.view().unwrap().dirty;
    export(&mut m, Ok(None));
    assert_eq!(message(&m), "PNG export canceled");
    assert_eq!(m.reason(CommandId::ExportPng), "");
    export(&mut m, Err("Disk full".into()));
    assert_eq!(message(&m), "Disk full");
    assert!(m.toast.as_ref().unwrap().error);
    assert_eq!(m.reason(CommandId::ExportPng), "");
    assert_eq!(m.view().unwrap().dirty, dirty);
}

/// vitest: App.test.ts "desktop editing workflow > reports a layer rendering failure before opening the native save dialog"
#[test]
fn export_reports_a_rendering_failure() {
    let mut m = corne();
    export(&mut m, Err("No layers to export".into()));
    assert!(message(&m).contains("No layers to export"));
    assert!(!m.busy());
    assert_eq!(m.reason(CommandId::ExportPng), "");
}

/// vitest: App.test.ts "desktop editing workflow > dismisses blank application areas without clearing control or field interactions"
///
/// State part only: the blank click clears the targets, a control click does not.
#[test]
fn blank_click_clears_targets_but_a_control_click_does_not() {
    let mut m = corne();
    let (a, _) = two_keys(&m);
    let revision = m.view().unwrap().revision;
    m.ui.selection = vec![a.clone()];
    m.ui.swap_mark = Some(vec![KeyRefDto {
        layer: 0,
        key: a.clone(),
    }]);
    m.ui.base_target = true;
    m.ui.combo_editing = Some(0);
    m.dispatch(Command::BlankClick);
    assert!(m.ui.selection.is_empty());
    assert_eq!(m.ui.swap_mark, None);
    assert!(!m.ui.base_target);
    assert_eq!(m.ui.combo_editing, None);
    m.ui.selection = vec![a.clone()];
    m.dispatch(Command::Run(CommandId::PanelKeymap));
    assert_eq!(m.ui.selection, vec![a]);
    assert_eq!(m.view().unwrap().revision, revision);
}

/// vitest: App.test.ts "desktop editing workflow > runs a toast action and keeps a sticky message until it is dismissed"
#[test]
fn sticky_toast_stays_and_runs_its_action() {
    let mut m = corne();
    let action = || ToastAction::Run {
        label: "Restart to update".into(),
        run: ToastRun::RestartToUpdate,
    };
    let fx = m.notify("vile 0.4.1 is ready", false, Some(action()), "", true);
    assert!(timers(&fx).is_empty(), "a sticky toast has no fade timer");
    assert!(m.toast_visible);
    m.dispatch(Command::DismissToast);
    assert!(!m.toast_visible);
    m.notify("vile 0.4.1 is ready", false, Some(action()), "", true);
    let fx = m.dispatch(Command::ToastAction);
    assert!(fx.contains(&Effect::RequestRestart));
    assert!(!m.toast_visible);
}

/// vitest: App.test.ts "desktop editing workflow > dismisses the context menu on an outside control click without canceling that control"
#[test]
fn context_menu_closes_on_an_outside_control_click_and_the_control_runs() {
    let mut m = corne();
    let (a, _) = two_keys(&m);
    m.dispatch(Command::MenuKey(a));
    assert!(m.sheets.menu.is_some());
    m.ui.canvas_panel = true;
    m.dispatch(Command::Run(CommandId::PanelKeymap));
    assert!(m.sheets.menu.is_none());
    assert!(!m.ui.canvas_panel);
}

/// vitest: App.test.ts "desktop editing workflow > selects one key and Shift-click adds another"
#[test]
fn shift_click_adds_a_key() {
    let mut m = corne();
    let (a, b) = two_keys(&m);
    click(&mut m, &a, false);
    click(&mut m, &b, true);
    assert_eq!(m.ui.selection, vec![a, b]);
}

/// vitest: App.test.ts "desktop editing workflow > Shift-click on a selected key removes it"
#[test]
fn shift_click_removes_a_selected_key() {
    let mut m = corne();
    let (a, b) = two_keys(&m);
    click(&mut m, &a, false);
    click(&mut m, &b, true);
    click(&mut m, &b, true);
    assert_eq!(m.ui.selection, vec![a.clone()]);
    click(&mut m, &a, true);
    assert!(m.ui.selection.is_empty());
}

/// vitest: App.test.ts "desktop editing workflow > Ctrl-click toggles a key off macOS"
///
/// The view decides which modifier means toggle; the model takes the flag.
#[test]
fn toggle_click_adds_then_removes_a_key() {
    let mut m = corne();
    let (a, b) = two_keys(&m);
    click(&mut m, &a, false);
    click(&mut m, &b, true);
    assert_eq!(m.ui.selection, vec![a.clone(), b.clone()]);
    click(&mut m, &b, true);
    assert_eq!(m.ui.selection, vec![a]);
}

/// vitest: App.test.ts "desktop editing workflow > a marquee moves the cursor to the first selected key"
///
/// State part only: the model receives the keys the view found inside the rectangle.
#[test]
fn marquee_moves_the_cursor_to_the_key_it_ended_on() {
    let mut m = corne();
    let (a, b) = two_keys(&m);
    click(&mut m, &b, false);
    assert_eq!(m.ui.selection, vec![b.clone()]);
    m.dispatch(Command::Marquee {
        ids: vec![a.clone()],
        additive: false,
        end: Some(a.clone()),
    });
    assert_eq!(m.ui.selection, vec![a.clone()]);
    assert_eq!(m.ui.cursor, a);
    assert_eq!(m.ui.anchor, Some(a.clone()));
    m.dispatch(Command::Marquee {
        ids: vec![b.clone()],
        additive: true,
        end: Some(b.clone()),
    });
    assert_eq!(m.ui.selection, vec![a, b]);
}

/// vitest: App.test.ts "desktop editing workflow > zooms the keymap board from the caption controls and remembers the level"
#[test]
fn zoom_steps_and_fit_are_stored_in_settings() {
    let mut m = corne();
    assert_eq!(m.settings.board_zoom, BoardZoom::Fit);
    m.dispatch(Command::BoardScale(1.0));
    let fx = m.dispatch(Command::Run(CommandId::ZoomIn));
    assert!(fx.contains(&Effect::SaveSettings));
    let BoardZoom::Scale(level) = m.settings.board_zoom else {
        panic!("zoom in leaves fit");
    };
    assert!((level - 1.1).abs() < 1e-9);
    assert_eq!(serde_json::to_value(m.settings.board_zoom).unwrap(), 1.1);
    let fx = m.dispatch(Command::Run(CommandId::ZoomFit));
    assert!(fx.contains(&Effect::SaveSettings));
    assert_eq!(m.settings.board_zoom, BoardZoom::Fit);
    assert_eq!(serde_json::to_value(m.settings.board_zoom).unwrap(), "fit");
}

/// The board's pointer zoom stores its level like the zoom buttons do.
#[test]
fn pointer_zoom_is_stored_in_settings() {
    let mut m = corne();
    let fx = m.dispatch(Command::SetBoardZoom(BoardZoom::Scale(1.7)));
    assert!(fx.contains(&Effect::SaveSettings));
    assert_eq!(m.settings.board_zoom, BoardZoom::Scale(1.7));
}

/// vitest: App.test.ts "desktop editing workflow > keeps the Keymap inspector as a floating card that collapses and remembers it"
///
/// State part only: collapsing is a persisted setting. The card layout is a view concern.
#[test]
fn inspector_collapse_is_remembered() {
    let mut m = corne();
    assert!(!m.settings.inspector_collapsed);
    let fx = m.dispatch(Command::Run(CommandId::ToggleInspector));
    assert!(m.settings.inspector_collapsed);
    assert!(fx.contains(&Effect::SaveSettings));
    let fx = m.dispatch(Command::Run(CommandId::ToggleInspector));
    assert!(!m.settings.inspector_collapsed);
    assert!(fx.contains(&Effect::SaveSettings));
}

#[test]
fn vim_mode_toggle_is_remembered() {
    let mut m = corne();
    assert!(!m.settings.vim_mode);
    assert!(!m.menu_checked(CommandId::ToggleVimMode));
    let fx = m.dispatch(Command::Run(CommandId::ToggleVimMode));
    assert!(m.settings.vim_mode);
    assert!(fx.contains(&Effect::SaveSettings));
    assert!(m.menu_checked(CommandId::ToggleVimMode));
    let fx = m.dispatch(Command::Run(CommandId::ToggleVimMode));
    assert!(!m.settings.vim_mode);
    assert!(fx.contains(&Effect::SaveSettings));
    assert!(!m.menu_checked(CommandId::ToggleVimMode));
}

/// vitest: App.test.ts "desktop editing workflow > uses a base patch when the inspector base slot is active"
#[test]
fn picker_patches_the_base_when_the_base_slot_is_active() {
    let mut m = corne();
    let (i, id) = bound_key(&m);
    let before = m.view().unwrap().layers[0][i].wire.clone();
    click(&mut m, &id, false);
    let fx = m.dispatch(Command::ToggleBaseTarget);
    assert!(fx.contains(&Effect::OpenBasicPicker));
    assert!(m.ui.base_target);
    assert_eq!(
        m.selected_paths(),
        vec![m.view().unwrap().layers[0][i].path.clone()]
    );
    let pick = if before.contains("KC_B") {
        picked(6, "KC_C")
    } else {
        picked(5, "KC_B")
    };
    m.dispatch(Command::Assign(pick));
    assert_eq!(message(&m), "Base changed");
    assert!(!m.ui.base_target);
    let after = m.view().unwrap().layers[0][i].wire.clone();
    assert_ne!(after, before);
    assert_ne!(after, "KC_NO");
}

/// vitest: App.test.ts "desktop editing workflow > keeps selection across board views and navigates the displayed matrix"
#[test]
fn board_view_keeps_the_selection_and_arrows_follow_the_matrix() {
    let mut m = corne();
    let (a, b) = two_keys(&m);
    let revision = m.view().unwrap().revision;
    m.ui.cursor = a.clone();
    m.ui.selection = vec![a];
    let fx = m.dispatch(Command::Run(CommandId::ViewMatrix));
    assert!(fx.contains(&Effect::SaveSettings));
    assert_eq!(m.settings.board_view, BoardView::Matrix);
    press(&mut m, key("ArrowRight"));
    assert_eq!(m.ui.selection, vec![b.clone()]);
    m.dispatch(Command::Run(CommandId::ViewKeyboard));
    assert_eq!(m.settings.board_view, BoardView::Keyboard);
    assert_eq!(m.ui.selection, vec![b]);
    assert_eq!(m.view().unwrap().revision, revision);
}

/// vitest: App.test.ts "desktop editing workflow > Shift+arrows select a range from the anchor, and plain arrows reset it"
#[test]
fn shift_arrows_extend_from_the_anchor_and_plain_arrows_reset() {
    let mut m = corne();
    let (a, b) = two_keys(&m);
    click(&mut m, &a, false);
    assert_eq!(m.ui.anchor, Some(a.clone()));
    let shift = |name: &str| vile_app_core::registry::KeyLike {
        shift_key: true,
        ..key(name)
    };
    press(&mut m, shift("ArrowRight"));
    assert_eq!(m.ui.cursor, b);
    assert_eq!(m.ui.anchor, Some(a.clone()));
    assert_eq!(m.ui.selection, vec![a.clone(), b]);
    press(&mut m, shift("ArrowLeft"));
    assert_eq!(m.ui.selection, vec![a.clone()]);
    press(&mut m, shift("ArrowRight"));
    press(&mut m, key("ArrowLeft"));
    assert_eq!(m.ui.cursor, a);
    assert_eq!(m.ui.anchor, Some(a.clone()));
    assert_eq!(m.ui.selection, vec![a]);
}

#[test]
fn home_and_end_jump_across_the_board() {
    let mut m = corne();
    let keys = m.view().unwrap().board.as_ref().unwrap().keys.clone();
    let first = keys[0].id.clone();
    let last = keys.last().unwrap().id.clone();
    let middle = keys[keys.len() / 2].id.clone();
    click(&mut m, &middle, false);
    press(&mut m, key("Home"));
    assert_eq!(m.ui.cursor, first);
    assert_eq!(m.ui.selection, vec![first.clone()]);
    press(&mut m, key("End"));
    assert_eq!(m.ui.cursor, last);
    assert_eq!(m.ui.selection, vec![last.clone()]);
    click(&mut m, &first, false);
    let shift = |name: &str| vile_app_core::registry::KeyLike {
        shift_key: true,
        ..key(name)
    };
    press(&mut m, shift("End"));
    assert_eq!(m.ui.cursor, last);
    assert_eq!(m.ui.anchor, Some(first.clone()));
    assert!(m.ui.selection.len() > 1);
    assert!(m.ui.selection.contains(&first));
    assert!(m.ui.selection.contains(&last));
}

/// vitest: App.test.ts "desktop editing workflow > edits combo triggers by code without changing its output"
#[test]
fn clicking_a_key_while_editing_a_combo_sets_a_trigger() {
    let mut m = corne();
    let combo = m.view().unwrap().combos[0].clone();
    let (i, id) = {
        let v = m.view().unwrap();
        v.layers[0]
            .iter()
            .enumerate()
            .find(|(_, c)| {
                c.code != 0 && !combo.keys.contains(&c.wire) && c.wire.starts_with("KC_")
            })
            .map(|(i, c)| (i, c.id.clone()))
            .unwrap()
    };
    let wire = m.view().unwrap().layers[0][i].wire.clone();
    m.ui.combo_editing = Some(0);
    click(&mut m, &id, false);
    let after = m.view().unwrap().combos[0].clone();
    assert_eq!(
        after.keys,
        vec![
            combo.keys[0].clone(),
            combo.keys[1].clone(),
            wire,
            "KC_NO".to_string()
        ]
    );
    assert_eq!(after.output, combo.output);
    assert!(
        m.ui.selection.is_empty(),
        "the click edits the combo, not the selection"
    );
}

/// vitest: App.test.ts "desktop editing workflow > stops editing combo triggers when the keymap is chosen again"
#[test]
fn choosing_the_keymap_stops_combo_trigger_editing() {
    let mut m = corne();
    let (_, b) = two_keys(&m);
    let revision = m.view().unwrap().revision;
    m.dispatch(Command::Run(CommandId::PanelCombos));
    m.dispatch(Command::ToggleTriggers(0));
    assert_eq!(m.ui.combo_editing, Some(0));
    m.dispatch(Command::Run(CommandId::PanelKeymap));
    assert_eq!(m.ui.combo_editing, None);
    click(&mut m, &b, false);
    assert_eq!(m.ui.selection, vec![b]);
    assert_eq!(m.view().unwrap().revision, revision);
}

/// vitest: App.test.ts "desktop editing workflow > lets Enter activate focused controls while SVG keys retain their own Enter action"
///
/// State part only: Enter on a control starts no edit, Enter on a board key does.
#[test]
fn enter_on_a_control_starts_no_edit_but_enter_on_a_board_key_does() {
    let mut m = corne();
    let (a, _) = two_keys(&m);
    m.dispatch(Command::Key {
        key: key("Enter"),
        target: KeyTarget::Control,
    });
    assert_eq!(m.ui.mode, Mode::Normal);
    m.dispatch(Command::Run(CommandId::PanelCombos));
    assert_eq!(m.ui.panel, Panel::Combos);
    m.dispatch(Command::EditKey(a));
    assert_eq!(m.ui.mode, Mode::Insert);
}

/// vitest: App.test.ts "desktop editing workflow > blocks board shortcuts in the context menu and activates its focused command"
///
/// State part only: focus and Tab order belong to the view.
#[test]
fn context_menu_blocks_board_shortcuts_and_runs_its_command() {
    let mut m = corne();
    let (i, id) = bound_key(&m);
    m.dispatch(Command::MenuKey(id.clone()));
    assert!(m.sheets.menu.is_some());
    let revision = m.view().unwrap().revision;
    press(&mut m, key("Delete"));
    press(&mut m, cmd("x"));
    assert_eq!(m.view().unwrap().revision, revision);
    m.dispatch(Command::Run(CommandId::ClearKeys));
    assert_eq!(m.view().unwrap().layers[0][i].wire, "KC_NO");
    assert!(m.sheets.menu.is_none());
    m.dispatch(Command::MenuKey(id));
    assert!(m.sheets.menu.is_some());
    press(&mut m, key("Escape"));
    assert!(m.sheets.menu.is_none());
}

/// vitest: App.test.ts "desktop editing workflow > does not assign to a field after changing panels or hiding the panel"
#[test]
fn picker_does_not_assign_to_a_field_after_the_panel_changes() {
    let mut m = corne();
    let revision = m.view().unwrap().revision;
    m.dispatch(Command::Run(CommandId::PanelCombos));
    m.dispatch(Command::SelectField("combo[0][0]".into()));
    assert_eq!(m.active_feature_path(), vec!["combo[0][0]".to_string()]);
    m.dispatch(Command::Run(CommandId::PanelMacros));
    m.dispatch(Command::Assign(picked(4, "KC_A")));
    assert_eq!(message(&m), "Select a key or keycode field first");
    assert_eq!(m.view().unwrap().revision, revision);
    m.dispatch(Command::Run(CommandId::PanelCombos));
    m.dispatch(Command::SelectField("combo[0][0]".into()));
    m.dispatch(Command::Run(CommandId::PanelKeymap));
    m.dispatch(Command::Assign(picked(4, "KC_A")));
    assert_eq!(message(&m), "Select a key or keycode field first");
    assert_eq!(m.view().unwrap().revision, revision);
}

/// vitest: App.test.ts "desktop editing workflow > requires a selected combo output while collecting triggers"
#[test]
fn picker_needs_the_combo_output_field_while_collecting_triggers() {
    let mut m = corne();
    let revision = m.view().unwrap().revision;
    m.ui.combo_editing = Some(0);
    assert_eq!(
        m.target_label(),
        "Select combo 0 output field for picker assignment"
    );
    m.dispatch(Command::Assign(picked(4, "KC_A")));
    assert!(message(&m).contains("output field"));
    assert_eq!(m.view().unwrap().revision, revision);
}

/// vitest: App.test.ts "desktop editing workflow > keeps review open after a save error and checks the refreshed revision"
#[cfg(unix)]
#[test]
fn review_stays_open_after_a_save_error_and_is_checked_again() {
    use std::os::unix::fs::PermissionsExt;
    let mut m = corne();
    let (_, id) = bound_key(&m);
    click(&mut m, &id, false);
    press(&mut m, key("Delete"));
    m.dispatch(Command::Run(CommandId::Save));
    let dir = std::path::PathBuf::from(m.view().unwrap().path.clone().unwrap())
        .parent()
        .unwrap()
        .to_path_buf();
    let mode = std::fs::metadata(&dir).unwrap().permissions().mode();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
    m.dispatch(Command::ConfirmSave);
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(mode)).unwrap();
    let review = m.sheets.review.clone().expect("review stays open");
    assert_eq!(review.revision, None);
    assert!(!review.error.is_empty());
    assert_eq!(message(&m), review.error);
    assert!(m.toast.as_ref().unwrap().error);
    assert!(m.view().unwrap().dirty);
    m.dispatch(Command::ConfirmSave);
    let review = m.sheets.review.clone().unwrap();
    assert_eq!(review.revision, Some(m.view().unwrap().revision));
    assert_eq!(review.error, "Review the current diff, then save again.");
    assert!(
        m.view().unwrap().dirty,
        "refreshing the review saves nothing"
    );
    m.dispatch(Command::ConfirmSave);
    assert!(m.sheets.review.is_none());
    assert!(!m.view().unwrap().dirty);
}

/// vitest: App.test.ts "desktop editing workflow > shows a macro draft across panels and projects its byte use"
///
/// State part only: the draft survives panel changes. The byte count is the macro editor's formula.
#[test]
fn macro_draft_survives_panel_changes_and_projects_bytes() {
    let mut m = corne();
    macro_draft(&mut m);
    m.dispatch(Command::Run(CommandId::PanelMacros));
    m.dispatch(Command::Run(CommandId::PanelCombos));
    assert!(m.has_drafts());
    assert_eq!(m.ui.draft_macro, Some(0));
    m.dispatch(Command::Run(CommandId::PanelMacros));
    assert_eq!(m.ui.panel, Panel::Macros);
    assert_eq!(m.ui.draft_macro, Some(0));
    // The macro holds "a" (2 bytes) and the draft "longer" (7 bytes).
    assert_eq!(projected_macro_total(2, 2, 7), 7);
}

/// Not in vitest: patching key parts and clearing or editing a field through the model.
#[test]
fn patch_edit_and_clear_field_go_through_the_session() {
    let mut m = corne();
    let (i, id) = bound_key(&m);
    click(&mut m, &id, false);
    m.dispatch(Command::Patch(KeyPartsPatch {
        base: Some(5),
        ..KeyPartsPatch::default()
    }));
    assert_ne!(m.view().unwrap().layers[0][i].code, 0);
    m.dispatch(Command::EditField("combo[0][0]".into()));
    assert_eq!(m.ui.mode, Mode::Insert);
    assert_eq!(m.ui.inspector_paths, vec!["combo[0][0]".to_string()]);
    m.ui.mode = Mode::Normal;
    m.dispatch(Command::ClearField("combo[0][4]".into()));
    assert_eq!(m.view().unwrap().combos[0].output, "KC_NO");
}

// ----- changes sheet, layer names, definition refresh, keyboard reads (second batch) -----

/// The UID inside `corne.vil`.
const CORNE_UID: &str = "5010774632021243529";

fn unit(path: &str, serial: &str) -> DeviceDto {
    DeviceDto {
        uid: Some(CORNE_UID.into()),
        serial: Some(serial.into()),
        ..corne_device(path)
    }
}

fn three_units() -> Vec<DeviceDto> {
    vec![
        unit("hid:1", "vial:f64c2b3c-1"),
        unit("hid:2", "vial:f64c2b3c-2"),
        DeviceDto {
            product: Some("Old board".into()),
            uid: None,
            vial_protocol: Some(5),
            error: Some("Unsupported Vial protocol 5; expected 6".into()),
            ..unit("hid:3", "vial:f64c2b3c-3")
        },
    ]
}

fn kb(path: &str) -> KeyboardDto {
    KeyboardDto {
        product: Some("Corne v4".into()),
        path: path.into(),
        uid: CORNE_UID.into(),
        read_at_ms: 0,
        duration_ms: 1250,
        requests: 617,
        definition_digest: "abc".into(),
    }
}

/// What the session returns for a keyboard read with no file behind it.
fn keyboard_view(s: &mut Session, path: &str) -> Result<ViewModel, String> {
    let mut v = s.open_path(&temp_copy("corne.vil"))?;
    v.path = None;
    v.dirty = false;
    v.diff_base = "device".into();
    v.revision += 1;
    v.keyboard = Some(kb(path));
    Ok(v)
}

/// What the session returns after a comparison with the keyboard at `path`.
fn compared_view(s: &mut Session, path: &str) -> Result<ViewModel, String> {
    let mut v = s.view().ok_or("no document")?;
    v.diff_base = "device".into();
    v.dirty = false;
    v.revision += 1;
    v.keyboard = Some(kb(path));
    Ok(v)
}

fn list_req(fx: &[Effect]) -> u64 {
    request_of(fx, |e| match e {
        Effect::ListDevices { request } => Some(*request),
        _ => None,
    })
}

fn read_req(fx: &[Effect]) -> u64 {
    request_of(fx, |e| match e {
        Effect::ReadDevice { request, .. } => Some(*request),
        _ => None,
    })
}

fn listed(m: &mut AppModel, fx: &[Effect], devices: Vec<DeviceDto>) -> Vec<Effect> {
    m.dispatch(Command::DevicesListed {
        request: list_req(fx),
        result: Ok(devices),
    })
}

/// A model that opened the keyboard at `path` without a file (the `fromKeyboard()` view).
fn from_keyboard(path: &str) -> AppModel {
    let mut m = empty();
    let fx = m.dispatch(Command::Run(CommandId::OpenKeyboard));
    listed(&mut m, &fx, three_units());
    let device = three_units().into_iter().find(|d| d.path == path).unwrap();
    let fx = m.dispatch(Command::PickDevice(device));
    m.on_device_read(read_req(&fx), |s| keyboard_view(s, path));
    m
}

/// Replaces the model's view through the definition refresh (the only way to hand it a custom view).
fn inject(m: &mut AppModel, edit: impl FnOnce(&mut ViewModel)) {
    let fx = m.start();
    let request = request_of(&fx, |e| match e {
        Effect::RefreshDefinition { request } => Some(*request),
        _ => None,
    });
    m.on_definition_refreshed(request, |s| {
        let mut v = s.view().ok_or("no document")?;
        edit(&mut v);
        Ok(v)
    });
}

fn name_layer(m: &mut AppModel, layer: usize, name: &str) {
    m.dispatch(Command::OpenRename {
        kind: "layer",
        index: layer,
    });
    m.dispatch(Command::RenameSubmit(name.into()));
}

fn board_ids(m: &AppModel) -> Vec<String> {
    m.view()
        .unwrap()
        .board
        .as_ref()
        .unwrap()
        .keys
        .iter()
        .map(|k| k.id.clone())
        .collect()
}

fn escape_in(m: &mut AppModel, target: KeyTarget) {
    m.dispatch(Command::Key {
        key: key("Escape"),
        target,
    });
}

/// vitest: App.test.ts "desktop editing workflow > announces keyboard selection and returns focus after closing review"
#[test]
fn keyboard_selection_then_review_opens_on_save_and_escape_closes_it() {
    let mut m = corne();
    let id = board_ids(&m)[0].clone();
    click(&mut m, &id, false);
    assert_eq!(m.ui.selection, vec![id]);
    let fx = m.dispatch(Command::Run(CommandId::Save));
    assert!(fx.contains(&Effect::Focus(FocusTarget::ReviewPrimary)));
    escape_in(&mut m, KeyTarget::Control);
    assert!(m.sheets.review.is_none());
}

/// vitest: App.test.ts "desktop editing workflow > follows the comparison in the count and the legend"
#[test]
fn count_follows_the_comparison() {
    let mut m = corne();
    let id = board_ids(&m)[1].clone();
    inject(&mut m, |v| {
        v.diff_base = "git".into();
        v.dirty = false;
        v.diff = vec![DiffLineDto {
            section: "layout".into(),
            line: "L0 r0c1: KC_A -> KC_B".into(),
            layer: Some(0),
            key_id: Some(id),
            index: None,
            field: None,
            old: "KC_A".into(),
            new: "KC_B".into(),
            old_description: "A".into(),
            new_description: "B".into(),
        }];
    });
    assert_eq!(m.count_text(), "1 since commit");
}

/// vitest: App.test.ts "desktop editing workflow > counts changes since the last save by default"
#[test]
fn count_defaults_to_changes_since_the_last_save() {
    let m = corne();
    assert_eq!(m.count_text(), "No changes");
    assert_eq!(m.view().unwrap().diff_base, "disk");
}

/// vitest: App.test.ts "desktop editing workflow > opens the changes sheet from the count without focusing save"
#[test]
fn changes_sheet_opens_from_the_count_without_focusing_save() {
    let mut m = corne();
    let fx = m.dispatch(Command::OpenChanges);
    let review = m.sheets.review.clone().unwrap();
    assert!(!review.focus_save);
    assert!(!review.save_as);
    assert!(!fx.contains(&Effect::Focus(FocusTarget::ReviewPrimary)));
}

/// vitest: App.test.ts "desktop editing workflow > lists a changed key and jumps to it"
#[test]
fn a_changed_key_is_listed_and_its_chip_jumps_to_it() {
    let mut m = corne();
    name_layer(&mut m, 0, "Base");
    let (_, id) = bound_key(&m);
    click(&mut m, &id, false);
    press(&mut m, key("Delete"));
    m.dispatch(Command::SelectLayer(3));
    m.dispatch(Command::OpenChanges);
    let groups = change_groups(m.view().unwrap());
    let group = groups.iter().find(|g| g.id == "layer-0").unwrap();
    assert!(group.title.contains("Layer 0 · Base"), "{}", group.title);
    assert!(group.count.contains("1 key"), "{}", group.count);
    assert_eq!(group.chips.len(), 1);
    let jump = group.chips[0].jump.clone().unwrap();
    assert_eq!(
        jump,
        ChangeJump::Keys {
            layer: 0,
            key_ids: vec![id.clone()]
        }
    );
    m.dispatch(Command::Jump(jump));
    assert!(m.sheets.review.is_none());
    assert_eq!(m.ui.layer, 0);
    assert_eq!(m.ui.selection, vec![id]);
}

/// vitest: App.test.ts "desktop editing workflow > shows a swap as one chip and selects both keys from it"
#[test]
fn a_swap_is_one_chip_that_selects_both_keys() {
    let mut m = corne();
    let (_, a) = bound_key(&m);
    let b = {
        let v = m.view().unwrap();
        let wire = v.layers[0].iter().find(|c| c.id == a).unwrap().wire.clone();
        v.layers[0]
            .iter()
            .find(|c| c.wire != wire && c.wire != "KC_NO" && c.wire != "KC_TRNS")
            .unwrap()
            .id
            .clone()
    };
    click(&mut m, &a, false);
    m.dispatch(Command::Run(CommandId::SwapKeys));
    click(&mut m, &b, false);
    let groups = change_groups(m.view().unwrap());
    let chips: Vec<_> = groups.iter().flat_map(|g| g.chips.iter()).collect();
    assert_eq!(chips.len(), 1);
    assert!(chips[0].text.contains(" ⇄ "), "{}", chips[0].text);
    assert_eq!(m.count_text(), "1 change");
    m.dispatch(Command::Jump(chips[0].jump.clone().unwrap()));
    assert_eq!(m.ui.layer, 0);
    let mut both = vec![a, b];
    both.sort();
    let mut selected = m.ui.selection.clone();
    selected.sort();
    assert_eq!(selected, both);
}

/// vitest: App.test.ts "desktop editing workflow > renames the layer whose tab menu was opened, and applies it as a rename op"
#[test]
fn rename_applies_to_the_layer_whose_tab_menu_was_opened() {
    let mut m = corne();
    name_layer(&mut m, 1, "Nav");
    m.dispatch(Command::SelectLayer(0));
    m.dispatch(Command::LayerMenu(1));
    assert_eq!(m.sheets.menu, Some(vile_app_core::app::MenuKind::Layer));
    m.dispatch(Command::Run(CommandId::RenameLayer));
    assert!(m.sheets.menu.is_none());
    let rename = m.sheets.rename.clone().unwrap();
    assert_eq!((rename.kind, rename.index), ("layer", 1));
    assert_eq!(rename.name, "Nav");
    m.dispatch(Command::RenameSubmit("Navigation".into()));
    assert!(m.sheets.rename.is_none());
    assert_eq!(m.view().unwrap().names.layers[&1], "Navigation");
}

/// vitest: App.test.ts "desktop editing workflow > opens the layer rename dialog from the pencil button beside the layer name"
#[test]
fn the_rename_button_opens_the_selected_layers_dialog() {
    let mut m = corne();
    name_layer(&mut m, 1, "Nav");
    m.dispatch(Command::SelectLayer(1));
    m.dispatch(Command::OpenRename {
        kind: "layer",
        index: 1,
    });
    let rename = m.sheets.rename.clone().unwrap();
    assert_eq!((rename.kind, rename.index), ("layer", 1));
    assert_eq!(rename.name, "Nav");
}

/// vitest: App.test.ts "desktop editing workflow > cancels a layer rename with Escape, a scrim click, or Cancel, but not a drag out of the field"
#[test]
fn rename_cancels_without_applying_a_change() {
    let mut m = corne();
    let revision = m.view().unwrap().revision;
    for cancel in 0..2 {
        m.dispatch(Command::LayerMenu(2));
        m.dispatch(Command::Run(CommandId::RenameLayer));
        assert!(m.sheets.rename.is_some());
        if cancel == 0 {
            escape_in(&mut m, KeyTarget::Dialog);
        } else {
            m.dispatch(Command::RenameCancel);
        }
        assert!(m.sheets.rename.is_none());
    }
    assert_eq!(m.view().unwrap().revision, revision);
}

/// vitest: App.test.ts "desktop editing workflow > renames the selected layer from the command palette"
#[test]
fn palette_renames_the_selected_layer() {
    let mut m = corne();
    m.dispatch(Command::SelectLayer(2));
    m.dispatch(Command::Run(CommandId::RenameLayer));
    let rename = m.sheets.rename.clone().unwrap();
    assert_eq!((rename.kind, rename.index), ("layer", 2));
    m.dispatch(Command::RenameSubmit("Symbols".into()));
    assert_eq!(m.view().unwrap().names.layers[&2], "Symbols");
}

/// vitest: App.test.ts "board edits during a macro draft > holds picker drops and key drags until the draft is applied"
#[test]
fn macro_draft_holds_drops_and_drags() {
    let mut m = corne();
    let ids = board_ids(&m);
    let revision = m.view().unwrap().revision;
    macro_draft(&mut m);
    m.dispatch(Command::DropKeycode {
        id: ids[0].clone(),
        wire: "KC_B".into(),
    });
    assert_eq!(m.view().unwrap().revision, revision);
    assert_eq!(
        message(&m),
        "Apply or revert the macro draft before assigning keys"
    );
    m.dispatch(Command::DragKey {
        from: ids[0].clone(),
        to: ids[1].clone(),
        copy: false,
    });
    assert_eq!(m.view().unwrap().revision, revision);
    assert_eq!(message(&m), "Apply or revert the macro draft first");
}

/// vitest: App.test.ts "board edits during a macro draft > holds the keycode dialog, its submit, and combo trigger clicks"
#[test]
fn macro_draft_holds_the_keycode_dialog_its_submit_and_trigger_clicks() {
    const ASSIGN: &str = "Apply or revert the macro draft before assigning keys";
    let mut m = corne();
    let ids = board_ids(&m);
    let revision = m.view().unwrap().revision;
    macro_draft(&mut m);
    m.dispatch(Command::EditKey(ids[0].clone()));
    assert_eq!(m.ui.mode, Mode::Normal);
    assert_eq!(message(&m), ASSIGN);

    // A dialog opened before the draft still refuses its submit.
    m.dispatch(Command::Draft {
        editor: "macros".into(),
        on: false,
        macro_index: None,
    });
    m.dispatch(Command::EditKey(ids[0].clone()));
    assert_eq!(m.ui.mode, Mode::Insert);
    macro_draft(&mut m);
    m.dispatch(Command::SubmitKeycode("KC_B".into()));
    assert_eq!(m.ui.mode, Mode::Normal);
    assert_eq!(m.view().unwrap().revision, revision);
    assert_eq!(message(&m), ASSIGN);

    // A swap armed before the draft still refuses its second click.
    let mark = vec![KeyRefDto {
        layer: 0,
        key: ids[1].clone(),
    }];
    m.ui.swap_mark = Some(mark.clone());
    click(&mut m, &ids[0], false);
    assert_eq!(m.view().unwrap().revision, revision);
    assert_eq!(m.ui.swap_mark, Some(mark));

    m.ui.swap_mark = None;
    m.ui.combo_editing = Some(0);
    click(&mut m, &ids[0], false);
    assert_eq!(m.view().unwrap().revision, revision);
    assert_eq!(message(&m), ASSIGN);
}

/// vitest: App.test.ts "definition refresh > reports a failed refresh in the toast, with the detail on hover"
#[test]
fn a_failed_definition_refresh_shows_in_the_toast_with_its_detail() {
    let mut m = corne();
    let fx = m.start();
    let request = request_of(&fx, |e| match e {
        Effect::RefreshDefinition { request } => Some(*request),
        _ => None,
    });
    m.on_definition_refreshed(request, |_| Err("HID read timed out".into()));
    let toast = m.toast.clone().unwrap();
    assert_eq!(toast.text, "Keyboard definition not refreshed");
    assert!(toast.error);
    assert_eq!(toast.detail, "HID read timed out");
    assert!(m.toast_visible);
}

/// vitest: App.test.ts "definition refresh > stays silent when the refresh succeeds"
#[test]
fn a_successful_definition_refresh_is_silent() {
    let mut m = corne();
    inject(&mut m, |_| {});
    assert!(m.toast.is_none());
    assert!(!m.toast_visible);
}

/// vitest: App.test.ts "keyboard reads > opens a keyboard without a file after an explicit choice between same-UID units"
#[test]
fn opens_a_keyboard_without_a_file_after_choosing_between_same_uid_units() {
    let mut m = empty();
    let fx = m.dispatch(Command::Run(CommandId::OpenKeyboard));
    let fx = listed(&mut m, &fx, three_units());
    assert!(fx.is_empty(), "nothing is read before a pick");
    let rows = m.sheets.picker.as_ref().unwrap().devices.clone();
    assert_eq!(rows.unwrap().unwrap().len(), 3);
    let fx = m.dispatch(Command::PickDevice(three_units()[1].clone()));
    let read = request_of(&fx, |e| match e {
        Effect::ReadDevice {
            request,
            path,
            kind: DeviceReadKind::Open { discard: false },
        } if path == "hid:2" => Some(*request),
        _ => None,
    });
    m.on_device_read(read, |s| keyboard_view(s, "hid:2"));
    assert!(m.sheets.picker.is_none());
    assert_eq!(m.file_name(), "Corne v4");
    assert_eq!(m.view().unwrap().keyboard.as_ref().unwrap().requests, 617);
    assert_eq!(message(&m), "Read Corne v4. Nothing was written to it.");
    assert_eq!(m.count_text(), "Matches keyboard");
}

/// vitest: App.test.ts "keyboard reads > explains an empty list"
#[test]
fn an_empty_keyboard_list_is_kept_and_cancel_closes_the_picker() {
    let mut m = empty();
    let fx = m.dispatch(Command::Run(CommandId::OpenKeyboard));
    listed(&mut m, &fx, vec![]);
    let devices = m.sheets.picker.as_ref().unwrap().devices.clone();
    assert_eq!(devices, Some(Ok(vec![])));
    m.dispatch(Command::ClosePicker);
    assert!(m.sheets.picker.is_none());
}

/// vitest: App.test.ts "keyboard reads > compares the open file with its keyboard and offers it as a comparison"
#[test]
fn compares_the_open_file_with_its_keyboard() {
    let mut m = corne();
    let fx = m.dispatch(Command::Run(CommandId::CompareKeyboard));
    assert_eq!(m.sheets.picker.as_ref().unwrap().mode, PickerMode::Compare);
    let other = DeviceDto {
        uid: Some("42".into()),
        product: Some("Other board".into()),
        ..unit("hid:9", "vial:f64c2b3c-9")
    };
    listed(&mut m, &fx, vec![other, unit("hid:1", "vial:f64c2b3c-1")]);
    let fx = m.dispatch(Command::PickDevice(unit("hid:1", "vial:f64c2b3c-1")));
    let read = request_of(&fx, |e| match e {
        Effect::ReadDevice {
            request,
            path,
            kind: DeviceReadKind::Compare,
        } if path == "hid:1" => Some(*request),
        _ => None,
    });
    m.on_device_read(read, |s| compared_view(s, "hid:1"));
    assert!(m.sheets.picker.is_none());
    assert_eq!(
        message(&m),
        "Compared with Corne v4. Nothing was written to it."
    );
    assert_eq!(m.view().unwrap().diff_base, "device");
    assert_eq!(m.count_text(), "Matches keyboard");
    assert!(m.menu_enabled(CommandId::DiffDevice));
}

/// vitest: App.test.ts "keyboard reads > writes the layout to the keyboard it was read from, then reads it again"
#[test]
fn writes_to_the_keyboard_it_was_read_from_then_reads_it_again() {
    let mut m = from_keyboard("hid:2");
    let fx = m.dispatch(Command::Run(CommandId::WriteKeyboard));
    listed(&mut m, &fx, three_units());
    let applying = m.sheets.applying.clone().unwrap();
    assert_eq!(
        (applying.path.as_str(), applying.name.as_str()),
        ("hid:2", "Corne v4")
    );
    assert!(!m.busy());
    let fx = m.dispatch(Command::ApplyDone);
    assert!(m.sheets.applying.is_none());
    let fx = listed(&mut m, &fx, three_units());
    let read = request_of(&fx, |e| match e {
        Effect::ReadDevice {
            request,
            path,
            kind: DeviceReadKind::Compare,
        } if path == "hid:2" => Some(*request),
        _ => None,
    });
    m.on_device_read(read, |s| compared_view(s, "hid:2"));
    assert_eq!(message(&m), "Read Corne v4 again after the write.");
    assert!(!m.busy());
}

/// vitest: App.test.ts "keyboard reads > writes to the keyboard at its new path after a replug"
#[test]
fn writes_at_the_new_path_after_a_replug() {
    let mut m = from_keyboard("hid:2");
    let fx = m.dispatch(Command::Run(CommandId::WriteKeyboard));
    listed(&mut m, &fx, vec![unit("hid:7", "vial:f64c2b3c-7")]);
    assert_eq!(m.sheets.applying.as_ref().unwrap().path, "hid:7");
}

/// vitest: App.test.ts "keyboard reads > asks which keyboard when its path is gone and two listed keyboards share its UID"
#[test]
fn asks_which_keyboard_when_two_share_the_uid() {
    let mut m = from_keyboard("hid:2");
    let fx = m.dispatch(Command::Run(CommandId::WriteKeyboard));
    let fx = listed(
        &mut m,
        &fx,
        vec![
            unit("hid:1", "vial:f64c2b3c-1"),
            unit("hid:8", "vial:f64c2b3c-8"),
        ],
    );
    assert!(m.sheets.applying.is_none());
    assert_eq!(m.sheets.picker.as_ref().unwrap().mode, PickerMode::Apply);
    assert!(fx.iter().any(|e| matches!(e, Effect::ListDevices { .. })));
}

/// vitest: App.test.ts "keyboard reads > reviews again at the keyboard's new path after a replug"
#[test]
fn review_again_uses_the_keyboards_new_path() {
    let mut m = from_keyboard("hid:2");
    let fx = m.dispatch(Command::Run(CommandId::WriteKeyboard));
    listed(&mut m, &fx, three_units());
    assert_eq!(m.sheets.applying.as_ref().unwrap().path, "hid:2");
    let fx = m.dispatch(Command::ApplyRetry);
    assert!(m.sheets.applying.is_none());
    listed(&mut m, &fx, vec![unit("hid:7", "vial:f64c2b3c-7")]);
    assert_eq!(m.sheets.applying.as_ref().unwrap().path, "hid:7");
}

/// vitest: App.test.ts "keyboard reads > opens the journal clean-up sheet from the palette without a layout"
#[test]
fn journal_cleanup_opens_without_a_layout() {
    let mut m = empty();
    m.dispatch(Command::Run(CommandId::CleanJournals));
    assert!(m.sheets.cleaning_journals);
    m.dispatch(Command::CloseJournals);
    assert!(!m.sheets.cleaning_journals);
}

/// vitest: App.test.ts "keyboard reads > picks the layout's keyboard before writing a file"
#[test]
fn a_file_layout_picks_its_keyboard_before_writing() {
    let mut m = corne();
    let fx = m.dispatch(Command::Run(CommandId::WriteKeyboard));
    assert!(m.sheets.applying.is_none());
    assert_eq!(m.sheets.picker.as_ref().unwrap().mode, PickerMode::Apply);
    let other = DeviceDto {
        uid: Some("42".into()),
        product: Some("Other board".into()),
        ..unit("hid:9", "vial:f64c2b3c-9")
    };
    listed(&mut m, &fx, vec![other, unit("hid:1", "vial:f64c2b3c-1")]);
    let fx = m.dispatch(Command::PickDevice(unit("hid:1", "vial:f64c2b3c-1")));
    assert!(fx.is_empty());
    assert!(m.sheets.picker.is_none());
    assert_eq!(m.sheets.applying.as_ref().unwrap().path, "hid:1");
}

/// vitest: App.test.ts "keyboard navigation fixes > swaps with Enter on the target key without opening the keycode dialog"
#[test]
fn enter_on_the_swap_target_swaps_without_the_keycode_dialog() {
    let mut m = corne();
    let (i, a) = bound_key(&m);
    let (j, b) = {
        let v = m.view().unwrap();
        let wire = &v.layers[0][i].wire;
        v.layers[0]
            .iter()
            .enumerate()
            .find(|(_, c)| &c.wire != wire)
            .map(|(j, c)| (j, c.id.clone()))
            .unwrap()
    };
    let (wire_a, wire_b) = {
        let l = &m.view().unwrap().layers[0];
        (l[i].wire.clone(), l[j].wire.clone())
    };
    m.ui.selection = vec![a.clone()];
    m.ui.cursor = a;
    m.dispatch(Command::Run(CommandId::SwapKeys));
    assert!(m.ui.swap_mark.is_some());
    m.dispatch(Command::EditKey(b));
    let l = &m.view().unwrap().layers[0];
    assert_eq!((l[i].wire.clone(), l[j].wire.clone()), (wire_b, wire_a));
    assert_eq!(m.ui.mode, Mode::Normal);
    assert_eq!(m.ui.swap_mark, None);
}

/// vitest: App.test.ts "keyboard navigation fixes > ignores board keys while a modal sheet is open"
#[test]
fn board_keys_are_ignored_while_a_modal_sheet_is_open() {
    let mut m = corne();
    m.dispatch(Command::Run(CommandId::CleanJournals));
    assert!(m.modal_open());
    let first = board_ids(&m)[0].clone();
    m.ui.selection = vec![first.clone()];
    let (layer, revision) = (m.ui.layer, m.view().unwrap().revision);
    press(&mut m, key("Delete"));
    press(&mut m, key("3"));
    press(
        &mut m,
        vile_app_core::registry::KeyLike {
            ctrl_key: true,
            ..cmd("z")
        },
    );
    assert_eq!(m.view().unwrap().revision, revision);
    assert!(!m.view().unwrap().can_redo);
    assert_eq!(m.ui.layer, layer);
    assert_eq!(m.ui.selection, vec![first]);
}

// ----- regions, board and editor keys, palette, shortcuts sheet, macro keys (last batch) -----

fn ctrl(name: &str) -> vile_app_core::registry::KeyLike {
    vile_app_core::registry::KeyLike {
        ctrl_key: true,
        ..key(name)
    }
}

fn ctrl_shift(name: &str) -> vile_app_core::registry::KeyLike {
    vile_app_core::registry::KeyLike {
        shift_key: true,
        ..ctrl(name)
    }
}

/// The keymap workspace with every region on screen and focus on the board.
fn keymap_regions(m: &mut AppModel) {
    m.dispatch(Command::RegionsVisible(vec![
        RegionId::Toolbar,
        RegionId::Workspaces,
        RegionId::Ribbon,
        RegionId::Board,
        RegionId::Inspector,
    ]));
    m.dispatch(Command::FocusIn(Some(RegionId::Board)));
}

fn focus_region(id: RegionId) -> Effect {
    Effect::Focus(FocusTarget::Region(id))
}

/// vitest: App.test.ts "regions > Ctrl+Shift+Tab moves from the board key to the layer ribbon"
#[test]
fn ctrl_shift_tab_moves_to_the_ribbon() {
    let mut m = corne();
    keymap_regions(&mut m);
    let fx = press(&mut m, ctrl_shift("Tab"));
    assert!(fx.contains(&focus_region(RegionId::Ribbon)));
}

/// vitest: App.test.ts "regions > returns to the element last focused in a region"
///
/// The model remembers the element; the view lands on it when it enters the region.
#[test]
fn a_region_remembers_the_element_last_focused_in_it() {
    let mut m = corne();
    keymap_regions(&mut m);
    let (first, second) = two_keys(&m);
    assert_eq!(
        m.ui.cursor, first,
        "the first key holds the roving tab stop"
    );
    m.dispatch(Command::FocusElement {
        region: RegionId::Board,
        element: second.clone(),
    });
    let fx = press(&mut m, ctrl("Tab"));
    assert!(fx.contains(&focus_region(RegionId::Inspector)));
    assert_eq!(m.regions.current(), Some(RegionId::Inspector));
    let fx = press(&mut m, ctrl_shift("Tab"));
    assert!(fx.contains(&focus_region(RegionId::Board)));
    assert_eq!(
        m.regions.entry_point(RegionId::Board, |_| true),
        Some(second.as_str())
    );
}

/// vitest: App.test.ts "regions > Escape on an inspector control focuses the board's tab stop"
#[test]
fn escape_on_an_inspector_control_focuses_the_board() {
    let mut m = corne();
    keymap_regions(&mut m);
    m.dispatch(Command::FocusIn(Some(RegionId::Inspector)));
    let fx = m.dispatch(Command::Key {
        key: key("Escape"),
        target: KeyTarget::Control,
    });
    assert!(fx.contains(&focus_region(RegionId::Board)));
    assert_eq!(m.regions.current(), Some(RegionId::Board));
}

/// vitest: App.test.ts "regions > Ctrl+3 opens Macros and focuses a slot"
#[test]
fn workspace_shortcut_opens_macros_and_focuses_the_slots() {
    let mut m = corne();
    keymap_regions(&mut m);
    let fx = press(&mut m, cmd("3"));
    assert!(m.ui.canvas_panel);
    assert_eq!(m.ui.panel, Panel::Macros);
    assert!(fx.contains(&focus_region(RegionId::Slots)));
    assert_eq!(m.regions.main(), RegionId::Slots);
}

/// vitest: App.test.ts "regions > Ctrl+Tab does not leave an open rename dialog"
#[test]
fn ctrl_tab_stays_inside_the_rename_dialog() {
    let mut m = corne();
    keymap_regions(&mut m);
    m.dispatch(Command::Run(CommandId::RenameLayer));
    assert!(m.sheets.rename.is_some());
    let fx = press(&mut m, ctrl("Tab"));
    assert!(!fx.iter().any(|e| matches!(e, Effect::Focus(_))));
    assert!(m.sheets.rename.is_some());
    assert_eq!(m.regions.current(), Some(RegionId::Board));
}

/// vitest: App.test.ts "regions > a digit does not change the layer in a feature workspace"
#[test]
fn a_digit_does_not_change_the_layer_in_a_feature_workspace() {
    let mut m = corne();
    assert!(m.view().unwrap().layer_count >= 3);
    press(&mut m, key("1"));
    assert_eq!(m.ui.layer, 1);
    press(&mut m, key("0"));
    press(&mut m, cmd("2"));
    assert_eq!(m.ui.panel, Panel::Combos);
    assert!(m.ui.canvas_panel);
    press(&mut m, key("1"));
    assert_eq!(m.ui.layer, 0);
}

/// vitest: App.test.ts "regions > ArrowLeft on a focused toolbar button does not move the board cursor"
#[test]
fn arrow_on_a_toolbar_button_does_not_move_the_cursor() {
    let mut m = corne();
    let (_, second) = two_keys(&m);
    m.ui.cursor = second.clone();
    m.dispatch(Command::Key {
        key: key("ArrowLeft"),
        target: KeyTarget::Roving,
    });
    assert_eq!(m.ui.cursor, second);
}

/// vitest: App.test.ts "regions > an arrow from inside the toolbar group never reaches the board"
#[test]
fn an_arrow_inside_the_toolbar_group_never_reaches_the_board() {
    let mut m = corne();
    let (first, _) = two_keys(&m);
    m.ui.cursor = first.clone();
    let fx = m.dispatch(Command::Key {
        key: key("ArrowRight"),
        target: KeyTarget::Roving,
    });
    assert_eq!(m.ui.cursor, first);
    assert!(!fx.iter().any(|e| matches!(e, Effect::RevealKey(_))));
}

/// vitest: App.test.ts "regions > Ctrl+R with focus on the board opens the rename dialog"
#[test]
fn ctrl_r_on_the_board_opens_the_rename_dialog() {
    let mut m = corne();
    press(&mut m, cmd("r"));
    let rename = m.sheets.rename.clone().unwrap();
    assert_eq!((rename.kind, rename.index), ("layer", 0));
}

/// vitest: App.test.ts "regions > Ctrl+R again closes the rename dialog"
#[test]
fn ctrl_r_again_closes_the_rename_dialog() {
    let mut m = corne();
    press(&mut m, cmd("r"));
    assert!(m.sheets.rename.is_some());
    m.dispatch(Command::Key {
        key: cmd("r"),
        target: KeyTarget::Dialog,
    });
    assert!(m.sheets.rename.is_none());
}

/// vitest: App.test.ts "regions > ArrowRight on the Keymap tab opens Combos"
///
/// The model ignores the arrow on the roving tab group; the group's activation then runs the
/// Combos workspace command.
#[test]
fn arrow_right_on_the_keymap_tab_opens_combos() {
    let mut m = corne();
    m.dispatch(Command::Key {
        key: key("ArrowRight"),
        target: KeyTarget::Roving,
    });
    assert!(!m.ui.canvas_panel);
    m.dispatch(Command::Run(CommandId::PanelCombos));
    assert_eq!(m.ui.panel, Panel::Combos);
    assert!(m.ui.canvas_panel);
}

/// vitest: App.test.ts "board and editor keys > Ctrl+A on the board key selects every key on the layer"
#[test]
fn select_all_selects_every_key_on_the_layer() {
    let mut m = corne();
    press(&mut m, cmd("a"));
    assert_eq!(
        m.ui.selection.len(),
        m.view().unwrap().board.as_ref().unwrap().keys.len()
    );
    assert_eq!(m.ui.selection, board_ids(&m));
}

#[test]
fn select_all_command_selects_every_key_on_the_layer() {
    let mut m = corne();
    m.dispatch(Command::Run(CommandId::SelectAll));
    assert_eq!(m.ui.selection, board_ids(&m));
    assert!(m.ui.inspector_paths.is_empty());
}

#[test]
fn jump_to_keys_emits_reveal_and_focus() {
    let mut m = corne();
    let id = board_ids(&m)[0].clone();
    let fx = m.dispatch(Command::Jump(ChangeJump::Keys {
        layer: 0,
        key_ids: vec![id.clone()],
    }));
    assert!(fx.contains(&Effect::Focus(FocusTarget::Key(id.clone()))));
    assert!(fx.contains(&Effect::RevealKey(id)));
}

/// vitest: App.test.ts "board and editor keys > Ctrl+A inside an input leaves the selection alone"
#[test]
fn select_all_in_a_text_field_leaves_the_selection() {
    let mut m = corne();
    let (_, second) = two_keys(&m);
    m.ui.selection = vec![second.clone()];
    m.dispatch(Command::Key {
        key: cmd("a"),
        target: KeyTarget::Text,
    });
    assert_eq!(m.ui.selection, vec![second]);
}

/// The path and wire of the first set trigger of combo 0.
fn first_set_trigger(m: &AppModel) -> (String, String) {
    let combo = &m.view().unwrap().combos[0];
    let i = combo.keys.iter().position(|k| k != "KC_NO").unwrap();
    (format!("combo[0][{i}]"), combo.keys[i].clone())
}

/// vitest: App.test.ts "board and editor keys > Enter on an active combo trigger field opens the keycode dialog and writes that field"
#[test]
fn enter_on_an_active_combo_field_opens_the_dialog_and_writes_that_field() {
    let mut m = corne();
    let (path, before) = first_set_trigger(&m);
    let wire = if before == "KC_B" { "KC_C" } else { "KC_B" };
    m.dispatch(Command::Run(CommandId::PanelCombos));
    m.dispatch(Command::SelectField(path.clone()));
    assert!(m.field_active(&path));
    m.dispatch(Command::EditField(path.clone()));
    assert_eq!(m.ui.mode, Mode::Insert);
    assert_eq!(m.ui.inspector_paths, vec![path.clone()]);
    m.dispatch(Command::SubmitKeycode(wire.into()));
    assert_eq!(m.view().unwrap().keycodes[&path].wire, wire);
    assert_eq!(m.ui.mode, Mode::Normal);
}

/// vitest: App.test.ts "board and editor keys > Enter on an inactive combo field does not open the keycode dialog"
///
/// The field only asks for the dialog once it is the inspector's single target (`field_active`).
#[test]
fn enter_on_an_inactive_combo_field_does_not_open_the_dialog() {
    let mut m = corne();
    m.dispatch(Command::Run(CommandId::PanelCombos));
    assert!(!m.field_active("combo[0][1]"));
    assert_eq!(m.ui.mode, Mode::Normal);
    m.dispatch(Command::SelectField("combo[0][0]".into()));
    assert!(!m.field_active("combo[0][1]"));
    assert_eq!(m.ui.mode, Mode::Normal);
}

/// vitest: App.test.ts "board and editor keys > Delete on an active combo trigger field writes KC_NO to that path"
#[test]
fn delete_on_an_active_combo_field_writes_kc_no() {
    let mut m = corne();
    let (path, _) = first_set_trigger(&m);
    m.dispatch(Command::Run(CommandId::PanelCombos));
    m.dispatch(Command::SelectField(path.clone()));
    assert!(m.field_active(&path));
    m.dispatch(Command::ClearField(path.clone()));
    assert_eq!(m.view().unwrap().keycodes[&path].wire, "KC_NO");
}

/// vitest: App.test.ts "board and editor keys > Choose triggers on board focuses a board key, and Done returns to the combo's slot"
#[test]
fn choose_triggers_focuses_a_board_key_and_done_returns_to_the_combo_slot() {
    let mut m = corne();
    m.dispatch(Command::Run(CommandId::PanelCombos));
    let fx = m.dispatch(Command::ToggleTriggers(0));
    assert_eq!(m.ui.combo_editing, Some(0));
    assert!(!m.ui.canvas_panel);
    assert!(fx.contains(&Effect::Focus(FocusTarget::Key(m.ui.cursor.clone()))));
    let fx = m.dispatch(Command::FinishTriggers);
    assert_eq!(m.ui.combo_editing, None);
    assert!(m.ui.canvas_panel);
    assert_eq!(m.ui.panel, Panel::Combos);
    assert!(fx.contains(&Effect::Focus(FocusTarget::Slot {
        panel: Panel::Combos,
        index: 0
    })));
}

/// vitest: App.test.ts "board and editor keys > Escape in trigger mode returns to the combo's slot the same way"
#[test]
fn escape_in_trigger_mode_returns_to_the_combo_slot() {
    let mut m = corne();
    m.dispatch(Command::Run(CommandId::PanelCombos));
    m.dispatch(Command::ToggleTriggers(0));
    let fx = press(&mut m, key("Escape"));
    assert_eq!(m.ui.combo_editing, None);
    assert!(m.ui.canvas_panel);
    assert_eq!(m.ui.panel, Panel::Combos);
    assert!(fx.contains(&Effect::Focus(FocusTarget::Slot {
        panel: Panel::Combos,
        index: 0
    })));
}

/// vitest: App.test.ts "board and editor keys > Alt+Enter on a focused board key opens the key menu without starting an edit"
///
/// The key's own handler opens the menu (`Command::MenuKey`); the window rule must not start an edit.
#[test]
fn alt_enter_on_a_board_key_opens_the_key_menu_without_an_edit() {
    let mut m = corne();
    let (first, _) = two_keys(&m);
    press(
        &mut m,
        vile_app_core::registry::KeyLike {
            alt_key: true,
            ..key("Enter")
        },
    );
    assert_eq!(m.ui.mode, Mode::Normal);
    m.dispatch(Command::MenuKey(first));
    assert_eq!(m.sheets.menu, Some(vile_app_core::app::MenuKind::Keys));
    assert_eq!(m.ui.mode, Mode::Normal);
}

/// vitest: App.test.ts "palette view, theme and layer commands > switches the board to the matrix from the palette"
#[test]
fn palette_switches_the_board_to_the_matrix() {
    let mut m = corne();
    assert_eq!(m.settings.board_view, BoardView::Keyboard);
    assert!(!m.menu_checked(CommandId::ViewMatrix));
    m.dispatch(Command::Run(CommandId::ViewMatrix));
    assert_eq!(m.settings.board_view, BoardView::Matrix);
    assert!(m.menu_checked(CommandId::ViewMatrix));
}

/// vitest: App.test.ts "palette view, theme and layer commands > goes to a layer from the palette with its number"
///
/// The palette's number prompt is view; the model gets the command with the number.
#[test]
fn palette_goes_to_a_layer_with_its_number() {
    let mut m = corne();
    m.dispatch(Command::Menu(CommandId::GoToLayer));
    assert_eq!(m.ui.mode, Mode::Palette);
    m.ui.mode = Mode::Normal;
    m.dispatch(Command::RunArg(CommandId::GoToLayer, 2));
    assert_eq!(m.ui.layer, 2);
}

/// vitest: App.test.ts "palette view, theme and layer commands > Ctrl+F on the board asks for the keycode finder and suppresses the default"
///
/// The finder request is the `FindKeycode` effect. Suppressing the WebView find bar is view.
#[test]
fn ctrl_f_on_the_board_asks_for_the_keycode_finder() {
    let mut m = corne();
    let fx = press(&mut m, cmd("f"));
    assert!(fx.contains(&Effect::FindKeycode));
}

/// vitest: App.test.ts "keyboard shortcuts sheet > opens with Ctrl+/ on the board and closes with Escape, returning focus to the board key"
///
/// Returning focus to the opener is the view's focus scope.
#[test]
fn shortcuts_sheet_opens_with_the_shortcut_and_closes_with_escape() {
    let mut m = corne();
    press(&mut m, cmd("/"));
    assert!(m.sheets.showing_shortcuts);
    m.dispatch(Command::Key {
        key: key("Escape"),
        target: KeyTarget::Dialog,
    });
    assert!(!m.sheets.showing_shortcuts);
}

/// vitest: App.test.ts "keyboard shortcuts sheet > opens from the palette command Help: keyboard shortcuts"
#[test]
fn shortcuts_sheet_opens_from_the_palette() {
    let mut m = corne();
    m.dispatch(Command::Run(CommandId::Shortcuts));
    assert!(m.sheets.showing_shortcuts);
}

// vitest-skip: App.test.ts "native menu > builds no menu outside Tauri, even on macOS" Tauri runtime check

/// Makes the first bound key of layer 0 macro 0, named Wake, which taps A. Returns that key's id
/// and the id of another key.
fn macro_board(m: &mut AppModel) -> (String, String) {
    let (i, id) = bound_key(m);
    inject(m, |v| {
        let path = v.layers[0][i].path.clone();
        let mut macro_key = v.keycodes[&path].clone();
        macro_key.code = 0x7700;
        macro_key.wire = "M0".into();
        macro_key.label = "M0".into();
        macro_key.description = "Macro Wake".into();
        macro_key.tooltip = "Play macro slot 0.".into();
        macro_key.category = "Macros".into();
        let mut tap_a = macro_key.clone();
        tap_a.code = 4;
        tap_a.wire = "KC_A".into();
        tap_a.label = "A".into();
        let cell = &mut v.layers[0][i];
        cell.wire = "M0".into();
        cell.label = "M0".into();
        cell.kind = "macro".into();
        cell.code = 0x7700;
        cell.description = "Macro 0".into();
        cell.tooltip = "Play macro slot 0.".into();
        cell.previous = "M0".into();
        cell.changed = false;
        v.macros = vec![MacroDto {
            index: 0,
            actions: vec![MacroActionDto {
                kind: "tap".into(),
                keys: vec!["KC_A".into()],
                text: String::new(),
                delay: 0,
            }],
        }];
        v.names.macros = [(0, "Wake".to_string())].into();
        v.keycodes.insert(path, macro_key);
        v.keycodes.insert("macro[0][0][1]".into(), tap_a);
    });
    let other = board_ids(m).into_iter().find(|k| *k != id).unwrap();
    (id, other)
}

/// vitest: App.test.ts "macro key hover on the board > adds the macro's name and actions to the key hover"
#[test]
fn macro_key_hover_has_the_name_and_actions() {
    let mut m = corne();
    let (id, _) = macro_board(&mut m);
    assert_eq!(m.key_hover(&id), "Play macro slot 0. · M0\nWake: A");
}

/// vitest: App.test.ts "macro key caption on the board > shows the macro name under the key label"
#[test]
fn macro_key_caption_is_the_macro_name() {
    let mut m = corne();
    let (id, other) = macro_board(&mut m);
    assert_eq!(m.key_caption(&id), Some("Wake".to_string()));
    assert_eq!(m.key_caption(&other), None);
}

/// vitest: App.test.ts "macro key in the inspector > shows the macro's actions and opens it in the Macros editor"
#[test]
fn macro_key_in_the_inspector_opens_the_macros_editor() {
    let mut m = corne();
    let (id, _) = macro_board(&mut m);
    m.ui.selection = vec![id.clone()];
    m.ui.cursor = id;
    assert_eq!(m.inspected_slot().unwrap().full, "A");
    m.dispatch(Command::OpenInspectedSlot);
    assert_eq!(m.ui.panel, Panel::Macros);
    assert!(m.ui.canvas_panel);
    assert_eq!(m.ui.reveal_macro, Some(0));
}

/// vitest: App.test.ts "desktop editing workflow > marks a layer tab with the yellow dot when the layer has changes"
#[test]
fn a_layer_with_changes_is_marked() {
    let mut m = corne();
    let (_, second) = two_keys(&m);
    inject(&mut m, |v| {
        v.diff = vec![DiffLineDto {
            section: "layout".into(),
            line: format!("L0 {second}: KC_A -> KC_B"),
            layer: Some(0),
            key_id: Some(second.clone()),
            index: None,
            field: None,
            old: "KC_A".into(),
            new: "KC_B".into(),
            old_description: "A".into(),
            new_description: "B".into(),
        }];
    });
    assert_eq!(m.changed_layers(), [0].into());
    assert_eq!(m.layer_tab_title(0), "Layer 0 · 0 · changed");
    assert_eq!(m.layer_tab_title(1), "Layer 1 · 1");
}

/// vitest: App.test.ts "desktop editing workflow > leaves layer tabs clean when nothing changed"
#[test]
fn layer_tabs_are_clean_when_nothing_changed() {
    let m = corne();
    assert!(m.changed_layers().is_empty());
    for layer in 0..m.view().unwrap().layer_count {
        assert!(!m.layer_tab_title(layer).contains("changed"));
    }
}

#[test]
fn set_write_guard_shares_write_state_and_refuses_close() {
    use vile_app_core::guards::{WRITE_RUNNING_TEXT, WriteGuard};

    let mut m = corne();
    let guard = WriteGuard::new();
    m.set_write_guard(guard.clone());
    assert!(!m.writing());

    let token = guard.begin();
    assert!(m.writing());
    let fx = m.dispatch(Command::RequestClose);
    assert!(!fx.iter().any(|e| matches!(e, Effect::CloseWindow)));
    assert_eq!(
        m.toast.as_ref().map(|t| t.text.as_str()),
        Some(WRITE_RUNNING_TEXT)
    );
    assert!(m.toast_visible);

    drop(token);
    assert!(!m.writing());
    let fx = m.dispatch(Command::RequestClose);
    assert!(fx.iter().any(|e| matches!(e, Effect::CloseWindow)));
}

#[test]
fn refresh_picker_relists_devices_when_idle() {
    let mut m = AppModel::new("macOS", vile_app_core::settings::Settings::default());
    let fx = m.dispatch(Command::Menu(CommandId::OpenKeyboard));
    let Some(Effect::ListDevices { request: r1 }) = fx.into_iter().next() else {
        panic!("expected ListDevices");
    };
    m.dispatch(Command::DevicesListed {
        request: r1,
        result: Ok(vec![]),
    });
    assert!(m.sheets.picker.as_ref().unwrap().devices.is_some());

    let fx = m.dispatch(Command::RefreshPicker);
    let Some(Effect::ListDevices { request: r2 }) = fx.into_iter().next() else {
        panic!("expected second ListDevices from RefreshPicker");
    };
    assert_ne!(r1, r2);
    assert!(m.sheets.picker.as_ref().unwrap().devices.is_none());

    // Calling RefreshPicker again while listing is in flight does nothing.
    assert!(m.dispatch(Command::RefreshPicker).is_empty());

    m.dispatch(Command::DevicesListed {
        request: r2,
        result: Ok(vec![]),
    });
    assert!(m.sheets.picker.as_ref().unwrap().devices.is_some());
}

#[test]
fn combo_selection_highlights_trigger_keys_while_editing_triggers() {
    use vile_session::OpDto;

    let mut m = corne();
    let trigger_id = m.view().unwrap().layers[0]
        .iter()
        .find(|c| c.wire == "KC_Q")
        .expect("KC_Q on layer 0")
        .id
        .clone();
    let other_id = bound_key(&m).1;
    m.dispatch(Command::ClickKey {
        id: other_id.clone(),
        toggle: false,
    });
    assert_eq!(m.combo_selection(), vec![other_id.clone()]);

    m.dispatch(Command::Run(CommandId::PanelCombos));
    let (ok, _) = m.apply_op(
        OpDto::SetCombo {
            index: 0,
            keys: vec![
                "KC_Q".into(),
                "KC_NO".into(),
                "KC_NO".into(),
                "KC_NO".into(),
            ],
            output: "KC_ESC".into(),
        },
        "Combo 0 updated",
    );
    assert!(ok);
    m.dispatch(Command::ToggleTriggers(0));
    assert_eq!(m.combo_selection(), vec![trigger_id]);
    m.dispatch(Command::FinishTriggers);
    assert_eq!(m.combo_selection(), vec![other_id]);
}

#[test]
fn take_reveal_slot_and_macro_consume_once() {
    use vile_app_core::modes::ChangeJump;

    let mut m = corne();
    m.dispatch(Command::Jump(ChangeJump::Slot {
        panel: Panel::Combos,
        index: 3,
    }));
    assert_eq!(m.take_reveal_slot(Panel::TapDances), None);
    assert_eq!(m.take_reveal_slot(Panel::Combos), Some(3));
    assert_eq!(m.take_reveal_slot(Panel::Combos), None);

    m.dispatch(Command::Jump(ChangeJump::Slot {
        panel: Panel::Macros,
        index: 2,
    }));
    assert_eq!(m.take_reveal_macro(), Some(2));
    assert_eq!(m.take_reveal_macro(), None);
}
