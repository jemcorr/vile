//! `AppModel` tests ported from `App.test.ts` and `lib/pending.test.ts`.

mod common;

use common::*;
use vile_app_core::app::{
    AppModel, Command, DeviceReadKind, Effect, EscapeStep, FocusTarget, Guarded, KeyTarget,
    PENDING_DELAY_MS, PendingEvent, PendingTracker, PickerMode, Timer, ToastAction, ToastRun,
    encoder_label, projected_macro_total, visible_encoder_paths,
};
use vile_app_core::focus::RegionId;
use vile_app_core::guards::WRITE_RUNNING_TEXT;
use vile_app_core::modes::{ChangeJump, Mode, Panel};
use vile_app_core::registry::CommandId;
use vile_app_core::settings::{BoardView, BoardZoom, ThemeMode};
use vile_core::KeyPartsPatch;
use vile_session::{DeviceDto, KeyRefDto, KeycodeView, Session};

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
    // vitest: "regions > Escape on an inspector control focuses the board's tab stop"
    let fx = m.dispatch(Command::Key {
        key: key("Escape"),
        target: KeyTarget::Control,
    });
    assert!(fx.contains(&Effect::Focus(FocusTarget::Region(RegionId::Board))));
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
    let windows = src.parent().unwrap().join("C:\\Users\\example\\layout.vil");
    std::fs::copy(&src, &windows).unwrap();
    let mut session = Session::new();
    session.open_path(&windows).unwrap();
    let m = AppModel::with_session(session, "MacIntel", Default::default());
    assert_eq!(m.file_name(), "layout.vil");
    assert!(!m.file_name().contains("C:\\Users"));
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

/// vitest: App.test.ts "desktop editing workflow > uses a base patch when the inspector base slot is active"
#[test]
fn picker_patches_the_base_when_the_base_slot_is_active() {
    let mut m = corne();
    let (i, id) = bound_key(&m);
    let before = m.view().unwrap().layers[0][i].wire.clone();
    click(&mut m, &id, false);
    let fx = m.dispatch(Command::ToggleBaseTarget);
    assert!(fx.contains(&Effect::FindKeycode));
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
