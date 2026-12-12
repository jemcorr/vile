//! Layer sheet export (`Effect::ExportLayers`) supporting PNG, SVG, and PDF via `vile-export`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use vile_app_core::geometry::matrix_geometry;
use vile_app_core::settings::BoardView;
use vile_export::cards::{
    AltRepeat, Combo, Features, KeyOverride, Keycode, MacroAction, MacroSlot, TapDance,
};
use vile_export::fonts::{FontMeasure, system_fontdb};
use vile_export::pdf::svg_to_pdf;
use vile_export::plan::{
    BoardKey, Cell, LayerExportView, LayerView, Measure, Rect, Theme, plan_layer_sheet,
};
use vile_export::png::{svg_to_png, validate_png};
use vile_export::svg::to_svg;
use vile_session::dto::ViewModel;

/// Default suggested filename for the layer sheet export prompt.
pub fn suggested_filename(view: &ViewModel) -> String {
    let stem = view
        .path
        .as_deref()
        .and_then(|p| Path::new(p).file_stem())
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("layout");
    format!("{stem}-layers.png")
}

/// The layer sheet data and the source path that its output must not replace.
pub struct ExportView {
    layers: LayerExportView,
    source_path: Option<PathBuf>,
}

/// Converts the current [`ViewModel`] snapshot into a self-contained export ready to
/// render off-thread, validating that there is geometry and non-empty layers to export.
pub fn build_export_view(
    view: &ViewModel,
    board_view: BoardView,
    dark: bool,
) -> Result<ExportView, String> {
    build_export_view_with_source(view, board_view, dark, view.path.as_deref().map(Path::new))
}

pub(crate) fn build_export_view_with_source(
    view: &ViewModel,
    board_view: BoardView,
    dark: bool,
    source_path: Option<&Path>,
) -> Result<ExportView, String> {
    let board = view
        .board
        .as_ref()
        .ok_or_else(|| "Open a layout with keyboard geometry first".to_string())?;
    let source_keys = if board_view == BoardView::Matrix {
        matrix_geometry(&board.keys)
    } else {
        board.keys.clone()
    };
    let keys = source_keys
        .into_iter()
        .map(|k| BoardKey {
            id: k.id,
            x: k.x,
            y: k.y,
            w: k.w,
            h: k.h,
            r: k.r,
            rx: k.rx,
            ry: k.ry,
            secondary: k.secondary.map(|s| Rect {
                x: s.x,
                y: s.y,
                w: s.w,
                h: s.h,
            }),
        })
        .collect();

    let layers = view
        .layers
        .iter()
        .enumerate()
        .map(|(index, cells)| LayerView {
            index,
            name: view.names.layers.get(&index).cloned(),
            cells: cells
                .iter()
                .map(|c| Cell {
                    id: c.id.clone(),
                    kind: c.kind.clone(),
                    label: c.label.clone(),
                    code: c.code,
                })
                .collect(),
        })
        .collect();

    let keycodes: BTreeMap<String, Keycode> = view
        .keycodes
        .iter()
        .map(|(path, kv)| {
            (
                path.clone(),
                Keycode {
                    code: kv.code,
                    category: kv.category.clone(),
                    label: kv.label.clone(),
                },
            )
        })
        .collect();

    let features = Features {
        layer_count: view.layers.len(),
        keycodes,
        combo_names: view.names.combos.clone(),
        macro_names: view.names.macros.clone(),
        combos: view
            .combos
            .iter()
            .map(|c| Combo {
                index: c.index,
                keys: c.keys.clone(),
                output: c.output.clone(),
                output_label: c.output_label.clone(),
            })
            .collect(),
        macros: view
            .macros
            .iter()
            .map(|m| MacroSlot {
                index: m.index,
                actions: m
                    .actions
                    .iter()
                    .map(|a| MacroAction {
                        kind: a.kind.clone(),
                        keys: a.keys.clone(),
                        text: a.text.clone(),
                        delay: a.delay,
                    })
                    .collect(),
            })
            .collect(),
        tap_dances: view
            .tap_dances
            .iter()
            .map(|td| TapDance {
                index: td.index,
                on_tap: td.on_tap.clone(),
                on_hold: td.on_hold.clone(),
                on_double_tap: td.on_double_tap.clone(),
                on_tap_hold: td.on_tap_hold.clone(),
                tapping_term: td.tapping_term,
            })
            .collect(),
        key_overrides: view
            .key_overrides
            .iter()
            .map(|ko| KeyOverride {
                index: ko.index,
                trigger: ko.trigger.clone(),
                replacement: ko.replacement.clone(),
                layers: ko.layers,
                trigger_mods: ko.trigger_mods,
            })
            .collect(),
        alt_repeat_keys: view
            .alt_repeat_keys
            .iter()
            .map(|ar| AltRepeat {
                index: ar.index,
                keycode: ar.keycode.clone(),
                alt_keycode: ar.alt_keycode.clone(),
                allowed_mods: ar.allowed_mods,
                options: ar.options,
            })
            .collect(),
    };

    let keyboard_name = view
        .keyboard
        .as_ref()
        .and_then(|k| k.product.as_deref())
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| {
            suggested_filename(view)
                .trim_end_matches("-layers.png")
                .to_string()
        });

    let export_view = LayerExportView {
        keyboard_name,
        keys,
        layers,
        theme: if dark { Theme::dark() } else { Theme::light() },
        features,
    };

    let fontdb = system_fontdb();
    let measure = FontMeasure::new(fontdb);
    let sheet = plan_layer_sheet(&export_view, &measure);
    sheet.validate().map_err(|e| e.to_string())?;
    Ok(ExportView {
        layers: export_view,
        source_path: source_path.map(Path::to_path_buf),
    })
}

/// Renders `export_view` to `.png`, `.svg`, or `.pdf` at `path` and writes atomically.
/// Returns the number of exported layers on success.
pub fn export_to_path(export_view: &ExportView, path: &Path) -> Result<usize, String> {
    const SOURCE_CONFLICT: &str = "Choose an export path other than the open layout file";
    if export_view.source_path.as_deref() == Some(path) {
        return Err(SOURCE_CONFLICT.into());
    }
    let fontdb = system_fontdb();
    let measure = FontMeasure::new(fontdb.clone());
    let sheet = plan_layer_sheet(&export_view.layers, &measure);
    sheet.validate().map_err(|e| e.to_string())?;
    let layers = sheet.tiles.len();
    let list = vile_export::display::build(&sheet, &measure);
    let svg = to_svg(&list, &|text, size, weight| {
        measure.text_width(text, size, weight)
    });

    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase());
    let bytes = match ext.as_deref() {
        Some("png") => {
            let png = svg_to_png(&svg, fontdb).map_err(|e| e.to_string())?;
            validate_png(&png)?;
            png
        }
        Some("svg") => svg.into_bytes(),
        Some("pdf") => svg_to_pdf(&svg).map_err(|e| e.to_string())?,
        _ => {
            return Err("Unsupported export format: choose a .png, .svg, or .pdf file name".into());
        }
    };

    // Resolve aliases immediately before writing, since rendering can take several seconds.
    if let Some(source) = export_view.source_path.as_deref()
        && path
            .canonicalize()
            .ok()
            .zip(source.canonicalize().ok())
            .is_some_and(|(target, layout)| target == layout)
    {
        return Err(SOURCE_CONFLICT.into());
    }
    vile_core::io::write_atomic(path, &bytes).map_err(|e| e.to_string())?;
    Ok(layers)
}
