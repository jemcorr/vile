use vile_export::plan::{BoardKey, Cell, LayerExportView, LayerView, Theme};
use vile_export::{ExportError, fonts, pdf, png, svg};

fn key(id: &str, x: f64, r: f64) -> BoardKey {
    BoardKey {
        id: id.into(),
        x,
        y: 0.0,
        w: 1.0,
        h: 1.0,
        r,
        rx: x,
        ry: 0.0,
        secondary: None,
    }
}

fn view() -> LayerExportView {
    let cell = |id: &str, label: &str, kind: &str, code: u16| Cell {
        id: id.into(),
        kind: kind.into(),
        label: label.into(),
        code,
    };
    LayerExportView {
        keyboard_name: "Test <board>".into(),
        keys: vec![key("a", 0.0, 0.0), key("b", 1.0, 15.0)],
        layers: vec![LayerView {
            index: 0,
            name: Some("Base".into()),
            cells: vec![
                cell("a", "A", "basic", 4),
                cell("b", "L1\nMO", "layer", 0x5201),
            ],
        }],
        theme: Theme::dark(),
        features: Default::default(),
    }
}

#[test]
fn svg_is_deterministic() {
    let db = fonts::system_fontdb();
    let first = svg::layer_svg(&view(), &db).unwrap();
    assert_eq!(first, svg::layer_svg(&view(), &db).unwrap());
    assert!(first.starts_with("<svg "));
    assert!(first.contains("Layer 0 · Base"));
    assert!(first.contains("Test &lt;board&gt;"));
}

#[test]
fn png_decodes_at_twice_the_sheet_size() {
    let db = fonts::system_fontdb();
    let svg_text = svg::layer_svg(&view(), &db).unwrap();
    // Sheet width is 360 + 2 * 24 = 408 (minimum tile width 360).
    assert!(svg_text.contains("width=\"408\""));
    let bytes = png::svg_to_png(&svg_text, db).unwrap();
    let image = tiny_skia::Pixmap::decode_png(&bytes).unwrap();
    assert_eq!(image.width(), 816);
    assert!(image.height() > 0);
    let pdf = pdf::svg_to_pdf(&svg_text).unwrap();
    assert!(pdf.starts_with(b"%PDF-"));
    assert_eq!(pdf, pdf::svg_to_pdf(&svg_text).unwrap());
}

#[test]
fn limits_are_enforced_without_panicking() {
    assert!(png::check_limits(16384, 1024).is_ok());
    assert!(png::check_limits(16385, 10).is_err());
    assert!(png::check_limits(4097, 4096).is_err());
    assert!(png::check_limits(0, 10).is_err());
    let db = fonts::system_fontdb();
    let wide = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"9000\" height=\"10\"/>";
    assert!(matches!(
        png::svg_to_png(wide, db.clone()),
        Err(ExportError::TooLarge { width: 18000, .. })
    ));
    let megapixels = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"4100\" height=\"2050\"/>";
    assert!(matches!(
        png::svg_to_png(megapixels, db),
        Err(ExportError::TooLarge { .. })
    ));
}

#[test]
fn empty_layouts_are_rejected() {
    let db = fonts::system_fontdb();
    let mut blank = view();
    blank.layers[0].cells.iter_mut().for_each(|c| c.code = 1);
    assert!(matches!(
        svg::layer_svg(&blank, &db),
        Err(ExportError::Empty(_))
    ));
    let mut no_keys = view();
    no_keys.keys.clear();
    assert!(matches!(
        svg::layer_svg(&no_keys, &db),
        Err(ExportError::Empty(_))
    ));
}
