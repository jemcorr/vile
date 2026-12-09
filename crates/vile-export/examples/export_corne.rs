//! Writes layer 0 of the Corne fixture as corne-l0.svg, .png and .pdf into the directory in argv[1].
//! Usage: cargo run -p vile-export --example export_corne -- <output dir>

use std::path::PathBuf;

use vile_export::plan::{BoardKey, Cell, LayerExportView, LayerView, Rect, Theme};
use vile_export::{fonts, pdf, png, svg};
use vile_session::Session;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out = PathBuf::from(
        std::env::args_os()
            .nth(1)
            .ok_or("usage: export_corne <output dir>")?,
    );
    std::fs::create_dir_all(&out)?;
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/corne.vil");
    let mut session = Session::new();
    session.open_path(&fixture)?;
    if let Some(home) = std::env::var_os("HOME") {
        // The definition cache the Tauri app uses, read only.
        session.set_cache_dir(
            PathBuf::from(home)
                .join("Library/Application Support/com.eduardocorrea.vile/definitions"),
        );
    }
    let model = session.view().ok_or("no document")?;
    let board = model.board.as_ref().ok_or("no keyboard geometry")?;
    let layer = model.layers.first().ok_or("no layers")?;
    let view = LayerExportView {
        keyboard_name: board.name.clone(),
        keys: board
            .keys
            .iter()
            .map(|k| BoardKey {
                id: k.id.clone(),
                x: k.x,
                y: k.y,
                w: k.w,
                h: k.h,
                r: k.r,
                rx: k.rx,
                ry: k.ry,
                secondary: k.secondary.as_ref().map(|s| Rect {
                    x: s.x,
                    y: s.y,
                    w: s.w,
                    h: s.h,
                }),
            })
            .collect(),
        layers: vec![LayerView {
            index: 0,
            name: model.names.layers.get(&0).cloned(),
            cells: layer
                .iter()
                .map(|c| Cell {
                    id: c.id.clone(),
                    kind: c.kind.clone(),
                    label: c.label.clone(),
                    code: c.code,
                })
                .collect(),
        }],
        theme: Theme::dark(),
    };
    let fontdb = fonts::system_fontdb();
    let svg_text = svg::layer_svg(&view, &fontdb)?;
    std::fs::write(out.join("corne-l0.svg"), &svg_text)?;
    std::fs::write(
        out.join("corne-l0.png"),
        png::svg_to_png(&svg_text, fontdb)?,
    )?;
    std::fs::write(out.join("corne-l0.pdf"), pdf::svg_to_pdf(&svg_text)?)?;
    Ok(())
}
