//! `AppModel` tests ported from `App.test.ts` and `lib/pending.test.ts`.

mod common;

use common::*;
use vile_app_core::app::{
    Command, DeviceReadKind, Effect, EscapeStep, FocusTarget, Guarded, KeyTarget, PENDING_DELAY_MS,
    PendingEvent, PendingTracker, PickerMode, Timer, ToastAction,
};
use vile_app_core::focus::RegionId;
use vile_app_core::guards::WRITE_RUNNING_TEXT;
use vile_app_core::modes::{ChangeJump, Mode, Panel};
use vile_app_core::registry::CommandId;
use vile_app_core::settings::{BoardView, ThemeMode};
use vile_session::DeviceDto;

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
