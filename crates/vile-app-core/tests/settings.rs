use std::fs;
use std::path::{Path, PathBuf};

use vile_app_core::settings::{
    BoardView, BoardZoom, Settings, ThemeMode, effective_theme, load, next_theme_mode,
    parse_theme_mode, save,
};
use vile_app_core::style::ThemeKind;

/// A fresh, empty directory under the system temp dir, unique per test name and process.
fn scratch_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "vile-settings-test-{}-{}",
        std::process::id(),
        name
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create scratch dir");
    dir
}

fn write_file(path: &Path, text: &str) {
    fs::write(path, text).expect("write fixture file");
}

/// vitest: lib/theme.test.ts "theme mode > cycles system, light, dark, then system"
#[test]
fn cycles_system_light_dark_then_system() {
    assert_eq!(next_theme_mode(ThemeMode::System), ThemeMode::Light);
    assert_eq!(next_theme_mode(ThemeMode::Light), ThemeMode::Dark);
    assert_eq!(next_theme_mode(ThemeMode::Dark), ThemeMode::System);
}

/// vitest: lib/theme.test.ts "theme mode > defaults to system for missing, unknown or invalid stored values"
#[test]
fn defaults_to_system_for_missing_unknown_or_invalid_stored_values() {
    assert_eq!(parse_theme_mode(None), ThemeMode::System);
    assert_eq!(parse_theme_mode(Some("sepia")), ThemeMode::System);
    assert_eq!(parse_theme_mode(Some("dark")), ThemeMode::Dark);
    assert_eq!(parse_theme_mode(Some("light")), ThemeMode::Light);
}

/// vitest: lib/theme.test.ts "theme mode > resolves system from the color scheme and keeps explicit choices"
#[test]
fn resolves_system_from_the_color_scheme_and_keeps_explicit_choices() {
    assert_eq!(effective_theme(ThemeMode::System, true), ThemeKind::Dark);
    assert_eq!(effective_theme(ThemeMode::System, false), ThemeKind::Light);
    assert_eq!(effective_theme(ThemeMode::Light, true), ThemeKind::Light);
    assert_eq!(effective_theme(ThemeMode::Dark, false), ThemeKind::Dark);
}

/// vitest: lib/theme.test.ts "theme mode > reads and writes the stored choice"
///
/// Ported onto the settings file, which replaces localStorage: a missing file reads as system,
/// and a saved `dark` reads back as dark and is stored under the `theme` key.
#[test]
fn reads_and_writes_the_stored_choice() {
    let dir = scratch_dir("reads_and_writes_the_stored_choice");
    let path = dir.join("settings.json");
    assert_eq!(load(&path).theme, ThemeMode::System);
    let settings = Settings {
        theme: ThemeMode::Dark,
        ..Settings::default()
    };
    save(&path, &settings).expect("save");
    let stored: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&path).expect("read")).expect("json");
    assert_eq!(stored["theme"], "dark");
    assert_eq!(load(&path).theme, ThemeMode::Dark);
    let _ = fs::remove_dir_all(&dir);
}

/// vitest: lib/theme.test.ts "theme mode > falls back to system and does not throw when storage throws"
///
/// Ported onto the settings file: an unreadable (corrupt) file reads as system, and a failed save
/// returns an error instead of panicking. The TypeScript ignores that error; the caller must too.
#[test]
fn falls_back_to_system_and_does_not_throw_when_storage_throws() {
    let dir = scratch_dir("falls_back_to_system");
    let corrupt = dir.join("corrupt.json");
    write_file(&corrupt, "{ not json");
    assert_eq!(load(&corrupt).theme, ThemeMode::System);

    let blocked_parent = dir.join("blocked");
    write_file(&blocked_parent, "a regular file, not a directory");
    let blocked = blocked_parent.join("settings.json");
    let settings = Settings {
        theme: ThemeMode::Light,
        ..Settings::default()
    };
    assert!(save(&blocked, &settings).is_err());

    assert_eq!(load(&dir.join("missing.json")).theme, ThemeMode::System);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn missing_file_gives_defaults() {
    let dir = scratch_dir("missing_file_gives_defaults");
    assert_eq!(load(&dir.join("absent.json")), Settings::default());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn defaults_match_the_spec() {
    let s = Settings::default();
    assert_eq!(s.theme, ThemeMode::System);
    assert_eq!(s.board_view, BoardView::Keyboard);
    assert_eq!(s.board_zoom, BoardZoom::Fit);
    assert_eq!(s.panel_side, 280.0);
    assert!(!s.inspector_collapsed);
}

#[test]
fn round_trip_save_and_load() {
    let dir = scratch_dir("round_trip_save_and_load");
    let path = dir.join("settings.json");
    let settings = Settings {
        theme: ThemeMode::Light,
        board_view: BoardView::Matrix,
        board_zoom: BoardZoom::Scale(1.5),
        panel_side: 300.0,
        inspector_collapsed: true,
        auto_updates: true,
        vim_mode: false,
    };
    save(&path, &settings).expect("save");
    assert_eq!(load(&path), settings);
    let text = fs::read_to_string(&path).expect("read");
    assert!(text.contains("\"boardView\""));
    assert!(text.contains("\"panelSide\""));
    assert!(text.contains("\"inspectorCollapsed\""));
    assert!(text.contains("\"autoUpdates\""));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn vim_mode_defaults_false_and_round_trips() {
    assert!(!Settings::default().vim_mode);

    let enabled: Settings = serde_json::from_str(r#"{"vimMode": true}"#).expect("deserialize");
    assert!(enabled.vim_mode);

    let invalid: Settings = serde_json::from_str(r#"{"vimMode": "yes"}"#).expect("deserialize");
    assert!(!invalid.vim_mode);

    let saved = Settings {
        vim_mode: true,
        ..Settings::default()
    };
    let text = serde_json::to_string(&saved).expect("serialize");
    let loaded: Settings = serde_json::from_str(&text).expect("deserialize");
    assert_eq!(loaded, saved);
}

#[test]
fn save_leaves_no_temp_file_behind() {
    let dir = scratch_dir("save_leaves_no_temp_file_behind");
    let path = dir.join("settings.json");
    save(&path, &Settings::default()).expect("save");
    let names: Vec<String> = fs::read_dir(&dir)
        .expect("read dir")
        .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, vec!["settings.json".to_string()]);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn corrupt_file_gives_defaults() {
    let dir = scratch_dir("corrupt_file_gives_defaults");
    let path = dir.join("settings.json");
    write_file(&path, "this is not json at all");
    assert_eq!(load(&path), Settings::default());
    write_file(&path, "[1, 2, 3]");
    assert_eq!(load(&path), Settings::default());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn saved_390_side_width_reads_as_280() {
    let dir = scratch_dir("saved_390_side_width_reads_as_280");
    let path = dir.join("settings.json");
    write_file(&path, r#"{"panelSide": 390}"#);
    assert_eq!(load(&path).panel_side, 280.0);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn side_width_below_240_is_raised_to_240() {
    let dir = scratch_dir("side_width_below_240_is_raised_to_240");
    let path = dir.join("settings.json");
    write_file(&path, r#"{"panelSide": 100}"#);
    assert_eq!(load(&path).panel_side, 240.0);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn invalid_board_zoom_reads_as_fit() {
    let dir = scratch_dir("invalid_board_zoom_reads_as_fit");
    let path = dir.join("settings.json");
    for raw in [
        r#"{"boardZoom": 0.1}"#,
        r#"{"boardZoom": 5}"#,
        r#"{"boardZoom": "2"}"#,
        r#"{"boardZoom": "fit"}"#,
        r#"{"boardZoom": null}"#,
    ] {
        write_file(&path, raw);
        assert_eq!(load(&path).board_zoom, BoardZoom::Fit, "input {raw}");
    }
    write_file(&path, r#"{"boardZoom": 0.25}"#);
    assert_eq!(load(&path).board_zoom, BoardZoom::Scale(0.25));
    write_file(&path, r#"{"boardZoom": 4}"#);
    assert_eq!(load(&path).board_zoom, BoardZoom::Scale(4.0));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn unknown_fields_are_ignored_and_missing_fields_default() {
    let dir = scratch_dir("unknown_fields_are_ignored");
    let path = dir.join("settings.json");
    write_file(&path, r#"{"theme": "dark", "futureKey": [1, 2]}"#);
    let s = load(&path);
    assert_eq!(s.theme, ThemeMode::Dark);
    assert_eq!(s.board_view, BoardView::Keyboard);
    assert_eq!(s.panel_side, 280.0);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn wrong_typed_values_fall_back_per_field() {
    let dir = scratch_dir("wrong_typed_values_fall_back_per_field");
    let path = dir.join("settings.json");
    write_file(
        &path,
        r#"{"theme": "sepia", "boardView": 3, "inspectorCollapsed": "yes", "panelSide": 300}"#,
    );
    let s = load(&path);
    assert_eq!(s.theme, ThemeMode::System);
    assert_eq!(s.board_view, BoardView::Keyboard);
    assert!(!s.inspector_collapsed);
    assert_eq!(s.panel_side, 300.0);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn save_into_missing_directory_is_an_error() {
    let dir = scratch_dir("save_into_missing_directory");
    let path = dir.join("no-such-dir").join("settings.json");
    assert!(save(&path, &Settings::default()).is_err());
    let _ = fs::remove_dir_all(&dir);
}

// The board-view and zoom preferences live in the settings file, so these localStorage
// cases are covered by the load and save tests above:
// vitest-skip: lib/matrix.test.ts "board view preference > defaults to the physical keyboard, including when storage is missing or throws" storage moved to the settings file
// vitest-skip: lib/matrix.test.ts "board view preference > round-trips the stored view under its own key" storage moved to the settings file
// vitest-skip: lib/zoom.test.ts "readZoom and writeZoom > falls back to fit for missing or invalid values" storage moved to the settings file
// vitest-skip: lib/zoom.test.ts "readZoom and writeZoom > reads a stored scale and writes the setting back" storage moved to the settings file
