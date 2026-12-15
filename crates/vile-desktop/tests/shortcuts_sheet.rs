//! The keyboard shortcuts sheet. Ported from `ShortcutsSheet.test.ts`; the rows come from the
//! core registry, so the tests read what the open sheet shows.

use std::path::PathBuf;

use gpui::{Entity, TestAppContext, VisualTestContext, px, size};
use vile_app_core::app::{AppModel, Command};
use vile_app_core::registry::{
    CommandId, KEY_HINTS, Platform, SHORTCUTS, find_shortcut, format_combo, platform_of,
};
use vile_app_core::settings::Settings;
use vile_desktop::menus;
use vile_desktop::startup::PLATFORM;
use vile_desktop::views::Shell;
use vile_desktop::views::shortcuts_sheet::{Group, MAC_NOTE, groups as sheet_groups, rows};
use vile_session::Session;

const SHORTCUTS_KEY: &str = if cfg!(target_os = "macos") {
    "cmd-/"
} else {
    "ctrl-/"
};
const PALETTE: &str = if cfg!(target_os = "macos") {
    "cmd-k"
} else {
    "ctrl-k"
};

fn fixture_copy(tag: &str) -> PathBuf {
    let src = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/corne.vil");
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("shortcuts-{tag}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let dst = dir.join("corne.vil");
    std::fs::copy(src, &dst).unwrap();
    dst
}

fn mount<'a>(cx: &'a mut TestAppContext, tag: &str) -> (Entity<Shell>, &'a mut VisualTestContext) {
    let path = fixture_copy(tag);
    cx.update(|cx| {
        vile_ui::text_input::bind_keys(cx);
        let (light, dark) = vile_desktop::theme::themes();
        vile_ui::theme::init(cx, light, dark, vile_ui::theme::ThemeMode::Dark);
        vile_desktop::startup::install_guards(cx);
        let b = menus::bindings(menus::current_platform(), |_| true, cx);
        cx.bind_keys(b);
        menus::install_handlers(cx);
    });
    cx.add_window_view(move |window, cx| {
        let mut session = Session::new();
        session.open_path(&path).unwrap();
        let model = AppModel::with_session(session, PLATFORM, Settings::default());
        Shell::new(model, window, cx)
    })
}

/// Opens the sheet with its shortcut.
fn open<'a>(cx: &'a mut TestAppContext, tag: &str) -> (Entity<Shell>, &'a mut VisualTestContext) {
    let (shell, cx) = mount(cx, tag);
    cx.simulate_keystrokes(SHORTCUTS_KEY);
    cx.run_until_parked();
    assert!(showing(&shell, cx));
    (shell, cx)
}

fn showing(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> bool {
    shell.read_with(cx, |s, cx| s.model(cx).sheets.showing_shortcuts)
}

fn groups(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> Vec<Group> {
    let sheet = shell
        .read_with(cx, |s, _| s.shortcuts.sheet().cloned())
        .expect("sheet");
    sheet.read_with(cx, |s, _| s.visible())
}

fn labels(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> Vec<String> {
    groups(shell, cx)
        .into_iter()
        .flat_map(|g| g.rows.into_iter().map(|r| r.label))
        .collect()
}

/// vitest: components/ShortcutsSheet.test.ts "ShortcutsSheet > renders every registry and hint label"
#[gpui::test]
fn renders_every_registry_and_hint_label(cx: &mut TestAppContext) {
    let (shell, cx) = open(cx, "labels");
    let shown = labels(&shell, cx);
    for entry in SHORTCUTS {
        assert!(shown.contains(&entry.label.to_string()), "{}", entry.label);
    }
    for hint in KEY_HINTS {
        assert!(shown.contains(&hint.label.to_string()), "{}", hint.label);
    }
    let headings: Vec<_> = groups(&shell, cx).iter().map(|g| g.heading).collect();
    assert_eq!(
        headings,
        [
            "Everywhere",
            "Board",
            "Layer tabs",
            "Slot lists",
            "Keycode picker",
            "Dialogs"
        ]
    );
}

/// vitest: components/ShortcutsSheet.test.ts "ShortcutsSheet > filters rows by label and by key text"
#[gpui::test]
fn filters_rows_by_label_and_by_key_text(cx: &mut TestAppContext) {
    let (shell, cx) = open(cx, "filter");
    cx.simulate_input("zoom");
    let shown = labels(&shell, cx);
    assert!(!shown.is_empty());
    for label in &shown {
        assert!(label.to_lowercase().contains("zoom"), "{label}");
    }
    // Key text: the Save combo finds the Save row.
    let p = platform_of(PLATFORM);
    let save = format_combo(&find_shortcut(CommandId::Save).unwrap().combos(p)[0], p);
    let sheet = shell
        .read_with(cx, |s, _| s.shortcuts.sheet().cloned())
        .unwrap();
    let all = ["backspace"; 4].join(" ");
    cx.simulate_keystrokes(&all);
    cx.simulate_input(&save.to_lowercase());
    assert_eq!(
        sheet.read_with(cx, |s, _| s.query().to_string()),
        save.to_lowercase()
    );
    assert!(labels(&shell, cx).contains(&"Save".to_string()));
}

/// vitest: components/ShortcutsSheet.test.ts "ShortcutsSheet > shows an empty message when nothing matches"
#[gpui::test]
fn shows_an_empty_message_when_nothing_matches(cx: &mut TestAppContext) {
    let (shell, cx) = open(cx, "empty");
    assert!(cx.debug_bounds("shortcuts-empty").is_none());
    cx.simulate_input("no such shortcut xyz");
    assert!(groups(&shell, cx).is_empty());
    assert!(cx.debug_bounds("shortcuts-empty").is_some());
}

/// vitest: components/ShortcutsSheet.test.ts "ShortcutsSheet > calls oncancel on Escape"
#[gpui::test]
fn escape_closes_the_sheet(cx: &mut TestAppContext) {
    let (shell, cx) = open(cx, "escape");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(!showing(&shell, cx));
    assert!(shell.read_with(cx, |s, _| s.overlays.is_empty()));
}

/// vitest: components/ShortcutsSheet.test.ts "ShortcutsSheet > calls oncancel on Ctrl+/ on a non-mac platform"
/// The platform's own shortcut (⌘/ on macOS) closes the sheet again, once, and does not reopen it.
#[gpui::test]
fn the_shortcut_closes_the_sheet_again(cx: &mut TestAppContext) {
    let (shell, cx) = open(cx, "again");
    cx.simulate_keystrokes(SHORTCUTS_KEY);
    cx.run_until_parked();
    assert!(!showing(&shell, cx));
    assert!(shell.read_with(cx, |s, _| s.overlays.is_empty()));
    cx.simulate_keystrokes(SHORTCUTS_KEY);
    cx.run_until_parked();
    assert!(showing(&shell, cx));
}

/// vitest: components/ShortcutsSheet.test.ts "ShortcutsSheet > shows no F-key text"
#[gpui::test]
fn shows_no_f_key_text(cx: &mut TestAppContext) {
    let (shell, cx) = open(cx, "fkeys");
    let is_f_key = |word: &str| {
        word.strip_prefix('F')
            .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
    };
    for row in groups(&shell, cx).into_iter().flat_map(|g| g.rows) {
        for text in std::iter::once(&row.label).chain(&row.keys) {
            for word in text.split(|c: char| !c.is_alphanumeric()) {
                assert!(!is_f_key(word), "{text}");
            }
        }
    }
}

/// The Help menu item opens the sheet and, with the sheet open, ⌘K does not open the palette.
#[gpui::test]
fn the_menu_opens_it_and_other_shortcuts_stay_blocked(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "menu");
    shell.update_in(cx, |s, window, cx| {
        s.dispatch(Command::Menu(CommandId::Shortcuts), window, cx)
    });
    cx.run_until_parked();
    assert!(showing(&shell, cx));
    cx.simulate_keystrokes(PALETTE);
    cx.run_until_parked();
    assert!(!shell.read_with(cx, |s, _| s.palette_open()));
    assert!(showing(&shell, cx));
}

/// Svelte anchors the sheet top-right: 68px below the window top, 24px from the right.
#[gpui::test]
fn the_sheet_keeps_its_24px_right_inset_on_narrow_windows(cx: &mut TestAppContext) {
    let (_shell, cx) = open(cx, "anchor");
    cx.simulate_resize(size(px(640.), px(540.)));
    let panel = cx.debug_bounds("overlay-panel").expect("panel");
    assert_eq!(panel.top(), px(68.));
    assert_eq!(panel.right(), px(616.));
    assert_eq!(panel.size.width, px(560.));
    assert!(panel.bottom() <= px(516.));
}

/// The vim group is listed last, and only while vim mode is on.
#[test]
fn vim_rows_are_grouped_last_and_only_when_on() {
    let on = sheet_groups(&rows(Platform::Mac, true), "");
    let last = on.last().expect("a last group");
    assert_eq!(last.heading, "Vim");
    assert!(last.rows.iter().any(|r| r.label == "Move"));
    let off = sheet_groups(&rows(Platform::Mac, false), "");
    assert!(!off.iter().any(|g| g.heading == "Vim"));
}

/// The note about Tab and Keyboard navigation shows on macOS only.
#[gpui::test]
fn the_keyboard_navigation_note_is_mac_only(cx: &mut TestAppContext) {
    let (_shell, cx) = open(cx, "note");
    assert_eq!(
        cx.debug_bounds("shortcuts-note").is_some(),
        cfg!(target_os = "macos")
    );
    assert!(MAC_NOTE.starts_with("Tab reaches every button only when Keyboard navigation is on"));
}
