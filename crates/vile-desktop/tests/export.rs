//! Layer sheet export tests (`WP6.2`): PNG, SVG, and PDF output from `vile-desktop::export`.

use std::path::PathBuf;

use vile_app_core::settings::BoardView;
use vile_desktop::export::{build_export_view, export_to_path, suggested_filename};
use vile_session::Session;

fn temp_dir(tag: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("export-{tag}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn exports_corne_layers_to_png_svg_and_pdf() {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/corne.vil");
    let mut session = Session::new();
    let view = session.open_path(&fixture).expect("open corne.vil");
    assert_eq!(suggested_filename(&view), "corne-layers.png");

    let export_view = build_export_view(&view, BoardView::Keyboard, true).expect("build export");
    let dir = temp_dir("formats");

    // PNG
    let png_path = dir.join("corne.png");
    let png_layers = export_to_path(&export_view, &png_path).expect("export png");
    assert!(png_layers > 0);
    let png_bytes = std::fs::read(&png_path).unwrap();
    assert!(
        png_bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
        "valid PNG signature"
    );

    // SVG
    let svg_path = dir.join("corne.svg");
    let svg_layers = export_to_path(&export_view, &svg_path).expect("export svg");
    assert_eq!(svg_layers, png_layers);
    let svg_text = std::fs::read_to_string(&svg_path).unwrap();
    assert!(svg_text.starts_with("<svg "));
    assert!(svg_text.contains("</svg>"));

    // PDF
    let pdf_path = dir.join("corne.pdf");
    let pdf_layers = export_to_path(&export_view, &pdf_path).expect("export pdf");
    assert_eq!(pdf_layers, png_layers);
    let pdf_bytes = std::fs::read(&pdf_path).unwrap();
    assert!(pdf_bytes.starts_with(b"%PDF-"), "valid PDF signature");

    // Unsupported extension fails cleanly without writing a file.
    let bad_path = dir.join("corne.txt");
    assert!(export_to_path(&export_view, &bad_path).is_err());
    assert!(!bad_path.exists());

    // No temp artifacts left behind.
    let mut names: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    assert_eq!(names, vec!["corne.pdf", "corne.png", "corne.svg"]);
}

#[test]
fn exported_layers_cannot_replace_the_open_layout() {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/corne.vil");
    let bytes = std::fs::read(&fixture).unwrap();
    let dir = temp_dir("open-layout");
    std::fs::create_dir(dir.join("subdir")).unwrap();

    for ext in ["png", "svg", "pdf"] {
        let filename = format!("layout.{ext}");
        let source = dir.join(&filename);
        std::fs::write(&source, &bytes).unwrap();
        let mut session = Session::new();
        let view = session.open_path(&source).unwrap();
        let export_view = build_export_view(&view, BoardView::Keyboard, true).unwrap();

        for target in [&source, &dir.join("subdir/..").join(&filename)] {
            let err = export_to_path(&export_view, target).unwrap_err();
            assert!(err.contains("open layout file"), "{err}");
            assert_eq!(std::fs::read(&source).unwrap(), bytes);
        }
    }
}
