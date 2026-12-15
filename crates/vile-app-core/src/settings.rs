//! Persisted viewer settings, and the pure theme logic from `app/src/lib/theme.ts`.

use std::fs;
use std::io;
use std::path::Path;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;

use crate::style::ThemeKind;

/// Smallest board zoom that is kept (`MIN_ZOOM` in `app/src/lib/zoom.ts`).
const MIN_ZOOM: f64 = 0.25;
/// Largest board zoom that is kept (`MAX_ZOOM` in `app/src/lib/zoom.ts`).
const MAX_ZOOM: f64 = 4.0;
/// Default card width of the side panel (`INSPECTOR_WIDTH` in `App.svelte`).
const DEFAULT_PANEL_SIDE: f64 = 280.0;
/// Old default width, saved for every viewer; read as unset (`OLD_INSPECTOR_WIDTH` in `App.svelte`).
const OLD_PANEL_SIDE: f64 = 390.0;
/// Smallest saved side width that is kept.
const MIN_PANEL_SIDE: f64 = 240.0;

/// The theme preference: follow the system, or force light or dark.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    /// Follow the system colour scheme.
    #[default]
    System,
    /// Always light.
    Light,
    /// Always dark.
    Dark,
}

impl ThemeMode {
    /// The TypeScript string for this mode.
    pub fn id(&self) -> &'static str {
        match self {
            ThemeMode::System => "system",
            ThemeMode::Light => "light",
            ThemeMode::Dark => "dark",
        }
    }
}

/// The board view: the physical layout, or the electrical matrix.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BoardView {
    /// The physical layout from the definition.
    #[default]
    Keyboard,
    /// Rows and columns as stored in the `.vil` file.
    Matrix,
}

/// The board zoom: fit the board to the viewport, or a fixed scale.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub enum BoardZoom {
    /// Fit to the viewport.
    #[default]
    Fit,
    /// A fixed scale, within `MIN_ZOOM..=MAX_ZOOM`.
    Scale(f64),
}

impl Serialize for BoardZoom {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            BoardZoom::Fit => serializer.serialize_str("fit"),
            BoardZoom::Scale(scale) => serializer.serialize_f64(*scale),
        }
    }
}

impl<'de> Deserialize<'de> for BoardZoom {
    /// Anything that is not a number in range, including `"fit"`, reads as `Fit`.
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        Ok(match value.as_f64() {
            Some(scale) if (MIN_ZOOM..=MAX_ZOOM).contains(&scale) => BoardZoom::Scale(scale),
            _ => BoardZoom::Fit,
        })
    }
}

/// The viewer settings that persist between runs. None of them reach the `.vil` file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// The theme preference.
    #[serde(deserialize_with = "lenient")]
    pub theme: ThemeMode,
    /// The board view.
    #[serde(deserialize_with = "lenient")]
    pub board_view: BoardView,
    /// The board zoom.
    pub board_zoom: BoardZoom,
    /// The side panel card width. A saved 390 is ignored and reads as 280.
    #[serde(deserialize_with = "panel_side_or_default")]
    pub panel_side: f64,
    /// Whether the inspector card is collapsed.
    #[serde(deserialize_with = "lenient")]
    pub inspector_collapsed: bool,
    /// Whether update checks run automatically in the background.
    #[serde(deserialize_with = "lenient")]
    pub auto_updates: bool,
    /// Whether vim keys drive navigation and editing.
    #[serde(deserialize_with = "lenient")]
    pub vim_mode: bool,
}

impl Default for Settings {
    /// System theme, keyboard view, fit zoom, 280 side width, inspector open, auto updates off, vim mode off.
    fn default() -> Self {
        Settings {
            theme: ThemeMode::System,
            board_view: BoardView::Keyboard,
            board_zoom: BoardZoom::Fit,
            panel_side: DEFAULT_PANEL_SIDE,
            inspector_collapsed: false,
            auto_updates: false,
            vim_mode: false,
        }
    }
}

/// Reads one field. A value of the wrong type falls back to the field's default.
fn lenient<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de> + Default,
{
    let value = Value::deserialize(deserializer)?;
    Ok(T::deserialize(value).unwrap_or_default())
}

/// Reads the side width. Non-numbers and the old 390 read as 280; numbers below 240 are raised to 240.
fn panel_side_or_default<'de, D: Deserializer<'de>>(deserializer: D) -> Result<f64, D::Error> {
    let value = Value::deserialize(deserializer)?;
    Ok(match value.as_f64() {
        Some(side) if side.is_finite() && side != OLD_PANEL_SIDE => side.max(MIN_PANEL_SIDE),
        _ => DEFAULT_PANEL_SIDE,
    })
}

/// System -> Light -> Dark -> System.
pub fn next_theme_mode(mode: ThemeMode) -> ThemeMode {
    match mode {
        ThemeMode::System => ThemeMode::Light,
        ThemeMode::Light => ThemeMode::Dark,
        ThemeMode::Dark => ThemeMode::System,
    }
}

/// Resolves a stored value. Anything unknown, or a missing value, means system.
pub fn parse_theme_mode(value: Option<&str>) -> ThemeMode {
    match value {
        Some("light") => ThemeMode::Light,
        Some("dark") => ThemeMode::Dark,
        _ => ThemeMode::System,
    }
}

/// Resolves the theme to draw. System follows the colour scheme; light and dark stay as chosen.
pub fn effective_theme(mode: ThemeMode, prefers_dark: bool) -> ThemeKind {
    match mode {
        ThemeMode::System if prefers_dark => ThemeKind::Dark,
        ThemeMode::System => ThemeKind::Light,
        ThemeMode::Light => ThemeKind::Light,
        ThemeMode::Dark => ThemeKind::Dark,
    }
}

/// Loads settings from `path`. A missing, unreadable or invalid file gives the defaults. Never panics.
pub fn load(path: &Path) -> Settings {
    fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        // A JSON array would otherwise fill the struct by position.
        .filter(Value::is_object)
        .and_then(|value| serde_json::from_value::<Settings>(value).ok())
        .unwrap_or_default()
}

/// Writes settings to `path` atomically: a temp file in the same directory is written and synced, then renamed over `path`.
/// The parent directory must exist. On error the temp file is removed.
pub fn save(path: &Path, s: &Settings) -> io::Result<()> {
    let text = serde_json::to_string_pretty(s).map_err(io::Error::other)?;
    vile_core::io::write_atomic(path, text.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_updates_defaults_false_and_round_trips() {
        let defaults = Settings::default();
        assert!(!defaults.auto_updates);

        let dir = std::env::temp_dir().join("vile-app-core-settings-auto-updates");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        let saved = Settings {
            auto_updates: true,
            ..defaults
        };
        save(&path, &saved).unwrap();
        assert!(load(&path).auto_updates);

        std::fs::write(&path, r#"{"autoUpdates":"bad"}"#).unwrap();
        assert!(!load(&path).auto_updates);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
