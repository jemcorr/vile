//! PNG checks and writes, from `app/src-tauri/src/layer_export.rs`.

use vile_export::png::{validate_png, write_png};

const PNG: &[u8] = include_bytes!("data/32x32.png");

/// tauri: rejects_invalid_and_oversized_images
#[test]
fn rejects_invalid_and_oversized_images() {
    assert!(validate_png(PNG).is_ok());
    assert!(validate_png(b"not a PNG").is_err());
    assert!(validate_png(&PNG[..PNG.len() - 12]).is_err());
    let mut oversized = PNG.to_vec();
    oversized[16..20].copy_from_slice(&16384u32.to_be_bytes());
    oversized[20..24].copy_from_slice(&16384u32.to_be_bytes());
    assert!(validate_png(&oversized).is_err());
}

/// tauri: writes_png_without_replacing_the_layout_or_damaging_files_on_failure
#[test]
fn writes_png_without_replacing_the_layout_or_damaging_files_on_failure() {
    let directory = std::env::temp_dir().join(format!(
        "vile-export-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&directory).unwrap();
    let layout = directory.join("layout.vil");
    let target = directory.join("layers.png");
    std::fs::write(&layout, "layout contents").unwrap();
    std::fs::write(&target, "old image").unwrap();
    assert!(write_png(&layout, Some(&layout), PNG).is_err());
    assert!(write_png(&target, Some(&layout), b"invalid").is_err());
    assert_eq!(std::fs::read(&target).unwrap(), b"old image");
    write_png(&target, Some(&layout), PNG).unwrap();
    assert_eq!(std::fs::read(&target).unwrap(), PNG);
    assert_eq!(std::fs::read_to_string(&layout).unwrap(), "layout contents");
    assert!(write_png(&target, Some(&target), PNG).is_err());
    assert!(write_png(&directory.join("missing/file.png"), Some(&layout), PNG).is_err());
    std::fs::remove_dir_all(directory).unwrap();
}
