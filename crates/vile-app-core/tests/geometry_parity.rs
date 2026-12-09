//! Parity of `hit_key` with `hitKey` in `app/src/lib/interactions.ts`.
//!
//! Fixtures: the ignored `dump_*` tests write `tests/fixtures/keys_<name>.json`; then
//! `node --experimental-strip-types tests/gen_hit_fixture.ts` writes `hit_<name>.json`.

use std::path::{Path, PathBuf};

use serde::Deserialize;
use vile_app_core::geometry::{Point, hit_key};
use vile_core::board::KeyRect;
use vile_session::dto::BoardKeyDto;

#[derive(Deserialize)]
struct KeyJson {
    id: String,
    row: usize,
    col: usize,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    #[serde(default)]
    r: f64,
    #[serde(default)]
    rx: f64,
    #[serde(default)]
    ry: f64,
    #[serde(default)]
    secondary: Option<KeyRect>,
    #[serde(default)]
    name: Option<String>,
}

#[derive(Deserialize)]
struct Case {
    x: f64,
    y: f64,
    hit: Option<String>,
}

#[derive(Deserialize)]
struct Fixture {
    keys: Vec<KeyJson>,
    cases: Vec<Case>,
}

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

fn to_dto(k: KeyJson) -> BoardKeyDto {
    BoardKeyDto {
        id: k.id,
        row: k.row,
        col: k.col,
        x: k.x,
        y: k.y,
        w: k.w,
        h: k.h,
        r: k.r,
        rx: k.rx,
        ry: k.ry,
        secondary: k.secondary,
        name: k.name,
    }
}

fn check(name: &str) {
    let text = std::fs::read_to_string(fixtures().join(format!("hit_{name}.json"))).unwrap();
    let fixture: Fixture = serde_json::from_str(&text).unwrap();
    let keys: Vec<BoardKeyDto> = fixture.keys.into_iter().map(to_dto).collect();
    assert_eq!(fixture.cases.len(), 1000);
    let mut hits = 0;
    for c in &fixture.cases {
        let got = hit_key(&keys, Point { x: c.x, y: c.y });
        assert_eq!(got, c.hit, "{name} at ({}, {})", c.x, c.y);
        hits += usize::from(got.is_some());
    }
    assert!(hits > 100, "{name}: too few hits ({hits}) to be meaningful");
}

#[test]
fn hit_key_matches_ts_on_corne() {
    check("corne");
}

#[test]
fn hit_key_matches_ts_on_most_rotated_profile() {
    let name = std::fs::read_dir(fixtures())
        .unwrap()
        .filter_map(|e| e.unwrap().file_name().into_string().ok())
        .find(|n| n.starts_with("hit_") && n != "hit_corne.json")
        .expect("a profile fixture");
    check(name.trim_start_matches("hit_").trim_end_matches(".json"));
}

fn write_keys(name: &str, keys: &[BoardKeyDto]) {
    let path = fixtures().join(format!("keys_{name}.json"));
    std::fs::write(&path, serde_json::to_string_pretty(keys).unwrap()).unwrap();
    eprintln!("wrote {} ({} keys)", path.display(), keys.len());
}

#[test]
#[ignore = "regenerates fixtures; needs the local definition cache"]
fn dump_corne_keys() {
    let mut session = vile_session::Session::new();
    let home = std::env::var_os("HOME").unwrap();
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/corne.vil");
    session.open_path(&path).unwrap();
    session.set_cache_dir(
        PathBuf::from(home).join("Library/Application Support/com.eduardocorrea.vile/definitions"),
    );
    let board = session.view().unwrap().board.unwrap();
    assert!(
        board.keys.iter().any(|k| k.r != 0.0),
        "corne has no rotated keys; geometry is matrix-only?"
    );
    write_keys("corne", &board.keys);
}

#[test]
#[ignore = "regenerates fixtures"]
fn dump_most_rotated_profile_keys() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/corne.vil");
    let (base, _) = vile_core::Document::load(&path).unwrap();
    let mut best: Option<(usize, &str, Vec<BoardKeyDto>)> = None;
    for name in vile_sim::Profile::names() {
        let profile = vile_sim::Profile::named(name);
        let definition: serde_json::Value = serde_json::from_slice(&profile.definition).unwrap();
        let mut doc = base.clone();
        doc.layout = vec![vec![
            vec![
                vile_core::Slot::Key(vile_core::Keycode(4));
                profile.cols
            ];
            profile.rows
        ]];
        let encoders = usize::from(profile.capacity.encoders);
        doc.encoder_layout = (encoders > 0).then(|| {
            vec![vec![
                [vile_core::Slot::Key(vile_core::Keycode(4)); 2];
                encoders
            ]]
        });
        doc.layout_options = 0;
        let board = match vile_core::geometry::from_vial_definition(&definition, &doc) {
            Ok(b) => b,
            Err(e) => {
                eprintln!("{name}: {e}");
                continue;
            }
        };
        let rotated = board.keys.iter().filter(|k| k.r != 0.0).count();
        eprintln!("{name}: {} keys, {rotated} rotated", board.keys.len());
        if best.as_ref().is_none_or(|b| rotated > b.0) {
            let keys = board
                .keys
                .iter()
                .map(|k| BoardKeyDto {
                    id: k.id.clone(),
                    row: k.row,
                    col: k.col,
                    x: k.x,
                    y: k.y,
                    w: k.w,
                    h: k.h,
                    r: k.r,
                    rx: k.rx,
                    ry: k.ry,
                    secondary: k.secondary.clone(),
                    name: k.name.clone(),
                })
                .collect();
            best = Some((rotated, name, keys));
        }
    }
    let (rotated, name, keys) = best.unwrap();
    eprintln!("most rotated: {name} ({rotated} rotated keys)");
    write_keys(name, &keys);
}
