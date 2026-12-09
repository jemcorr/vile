//! `vile-app --screenshots <dir>`: renders the shell offscreen with `tests/fixtures/corne.vil`
//! open, in light and dark at 1100×760, and writes `shell-<theme>.png`; then the most rotated
//! simulator profile (`board-rotated.png`) and corne with three keys selected
//! (`board-selected.png`), both dark. Review aid, not a
//! pixel test. Must run on the process main thread (macOS platform), hence a binary flag.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{AnyWindowHandle, AppContext as _, VisualTestAppContext, px, size};
use vile_app_core::app::AppModel;
use vile_app_core::settings::Settings;
use vile_session::Session;
use vile_ui::controls::Assets;

use crate::startup::PLATFORM;
use crate::views::Shell;

/// The fixture the screenshots show.
pub fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/corne.vil")
}

/// A model with corne.vil open (read only) and the simulator's definition attached, so the
/// board has real geometry.
fn model() -> AppModel {
    let mut session = Session::new();
    session.open_path(&fixture()).expect("open corne.vil");
    match session
        .document()
        .cloned()
        .and_then(|doc| {
            let cache = vile_device::worker::refresh_definition(doc.clone())?;
            Ok((cache.board(&doc)?, cache.macro_capacity))
        })
        .and_then(|(board, cap)| session.attach_board(board, cap))
    {
        Ok(_) => {}
        Err(e) => eprintln!("geometry: {e}; using the matrix fallback"),
    }
    AppModel::with_session(session, PLATFORM, Settings::default())
}

/// A model over a device read of the simulator profile `name` (blank keymap).
fn profile_model(name: &str) -> AppModel {
    let mut backend = vile_apply::backend::sim(name).expect("simulator");
    let path = backend.list().expect("list")[0].path.clone();
    let read = vile_device::worker::read_selected(backend.as_mut(), &path, Default::default())
        .expect("read");
    let mut session = Session::new();
    session.open_device_read(read).expect("open read");
    AppModel::with_session(session, PLATFORM, Settings::default())
}

/// The profile with the largest key rotation.
fn most_rotated() -> &'static str {
    [
        "corne-owner",
        "crkbd-vial",
        "bdn9-rev2",
        "southpaw-fullsize",
        "elora",
        "bigbae",
        "winry315",
    ]
    .into_iter()
    .max_by(|a, b| {
        let r = |n: &str| {
            profile_model(n)
                .view()
                .and_then(|v| v.board.as_ref())
                .map_or(0.0, |b| {
                    b.keys.iter().map(|k| k.r.abs()).fold(0.0, f64::max)
                })
        };
        r(a).total_cmp(&r(b))
    })
    .unwrap_or("corne-owner")
}

fn shoot(cx: &mut VisualTestAppContext, model: AppModel, path: &Path) {
    let window = cx
        .open_offscreen_window(size(px(1100.), px(760.)), |window, cx| {
            cx.new(|cx| Shell::new(model, window, cx))
        })
        .expect("open window");
    let any: AnyWindowHandle = window.into();
    cx.run_until_parked();
    cx.capture_screenshot(any).expect("layout capture");
    cx.run_until_parked();
    cx.capture_screenshot(any)
        .expect("capture")
        .save(path)
        .expect("write png");
    println!("wrote {}", path.display());
    cx.update_window(any, |_, window, _| window.remove_window())
        .expect("close window");
    cx.run_until_parked();
}

/// Writes the screenshots into `dir`.
pub fn write(dir: &Path) {
    std::fs::create_dir_all(dir).expect("create output dir");
    crate::apply::install_simulator();
    let platform = gpui_platform::current_platform(false);
    let mut cx = VisualTestAppContext::with_asset_source(platform, Arc::new(Assets));
    cx.update(|cx| {
        vile_ui::text_input::bind_keys(cx);
        let (light, dark) = crate::theme::themes();
        vile_ui::theme::init(cx, light, dark, vile_ui::theme::ThemeMode::Light);
    });
    for (mode, name) in [
        (vile_ui::theme::ThemeMode::Light, "light"),
        (vile_ui::theme::ThemeMode::Dark, "dark"),
    ] {
        cx.update(|cx| vile_ui::theme::set_mode(cx, mode));
        shoot(&mut cx, model(), &dir.join(format!("shell-{name}.png")));
    }
    let name = most_rotated();
    println!("most rotated profile: {name}");
    shoot(&mut cx, profile_model(name), &dir.join("board-rotated.png"));
    let mut selected = model();
    let ids: Vec<String> = selected
        .view()
        .and_then(|v| v.board.as_ref())
        .map(|b| {
            b.keys
                .iter()
                .skip(7)
                .take(3)
                .map(|k| k.id.clone())
                .collect()
        })
        .unwrap_or_default();
    for id in ids {
        selected.dispatch(vile_app_core::app::Command::ClickKey { id, toggle: true });
    }
    shoot(&mut cx, selected, &dir.join("board-selected.png"));
    shoot(
        &mut cx,
        inspector_model(),
        &dir.join("inspector-selected.png"),
    );
    cx.update(|cx| vile_ui::theme::set_mode(cx, vile_ui::theme::ThemeMode::Dark));
    picker_shots(&mut cx, dir);
    builder_shots(&mut cx, dir);
    keycode_shot(&mut cx, dir);
    changes_shot(&mut cx, dir);
    shortcuts_shot(&mut cx, dir);
    let mut zoomed = model();
    zoomed.dispatch(vile_app_core::app::Command::SetBoardZoom(
        vile_app_core::settings::BoardZoom::Scale(2.5),
    ));
    shoot(&mut cx, zoomed, &dir.join("board-zoomed.png"));
    shoot(
        &mut cx,
        layer_bar_model(),
        &dir.join("layer-bar-rename.png"),
    );
}

/// A model with one mod-tap key selected (`MT(MOD_LSFT, KC_A)`), for the inspector card.
fn inspector_model() -> AppModel {
    use vile_app_core::app::Command;
    let mut m = model();
    let id = m
        .view()
        .and_then(|v| v.board.as_ref())
        .and_then(|b| b.keys.get(8))
        .map(|k| k.id.clone())
        .expect("a board key");
    m.dispatch(Command::ClickKey { id, toggle: false });
    m.dispatch(Command::SubmitKeycode("LSFT_T(KC_A)".into()));
    m
}

/// Writes `picker-category.png` (the Mods popup open) and `picker-search.png` (a search with
/// results), both dark, with the screenshot mode's already-installed theme.
fn picker_shots(cx: &mut VisualTestAppContext, dir: &Path) {
    for (name, search) in [("picker-category.png", false), ("picker-search.png", true)] {
        let window = cx
            .open_offscreen_window(size(px(1100.), px(760.)), |window, cx| {
                cx.new(|cx| Shell::new(model(), window, cx))
            })
            .expect("open window");
        let any: AnyWindowHandle = window.into();
        cx.run_until_parked();
        let shell = window.root(cx).expect("shell");
        cx.update_window(any, |_, window, cx| {
            shell.update(cx, |s, cx| {
                s.picker.update(cx, |p, cx| {
                    if search {
                        p.show("Search", window, cx);
                        p.type_query("ctrl", window, cx);
                    } else {
                        p.show("Modifiers", window, cx);
                    }
                })
            })
        })
        .expect("open picker");
        cx.run_until_parked();
        cx.capture_screenshot(any).expect("layout capture");
        cx.run_until_parked();
        cx.capture_screenshot(any)
            .expect("capture")
            .save(dir.join(name))
            .expect("write png");
        println!("wrote {}", dir.join(name).display());
        cx.update_window(any, |_, window, _| window.remove_window())
            .expect("close window");
        cx.run_until_parked();
    }
}

/// Writes `picker-builder-layers.png` (LT on layer 2) and `picker-builder-modifiers.png` (OSM with
/// Ctrl and Gui), both dark.
fn builder_shots(cx: &mut VisualTestAppContext, dir: &Path) {
    use vile_app_core::picker::BuildKind;
    for (name, category, kind, layer, mods) in [
        ("picker-builder-layers.png", "Layers", BuildKind::Lt, 2, 8),
        (
            "picker-builder-modifiers.png",
            "Modifiers",
            BuildKind::Osm,
            0,
            9,
        ),
    ] {
        let window = cx
            .open_offscreen_window(size(px(1100.), px(760.)), |window, cx| {
                cx.new(|cx| Shell::new(model(), window, cx))
            })
            .expect("open window");
        let any: AnyWindowHandle = window.into();
        cx.run_until_parked();
        let shell = window.root(cx).expect("shell");
        cx.update_window(any, |_, window, cx| {
            shell.update(cx, |s, cx| {
                s.picker.update(cx, |p, cx| {
                    p.show(category, window, cx);
                    p.set_build_state(kind, layer, mods, cx);
                })
            })
        })
        .expect("open picker");
        cx.run_until_parked();
        cx.capture_screenshot(any).expect("layout capture");
        cx.run_until_parked();
        cx.capture_screenshot(any)
            .expect("capture")
            .save(dir.join(name))
            .expect("write png");
        println!("wrote {}", dir.join(name).display());
        cx.update_window(any, |_, window, _| window.remove_window())
            .expect("close window");
        cx.run_until_parked();
    }
}

/// Writes `keycode-dialog.png`: the type-a-keycode dialog with completions for `esc`, dark.
fn keycode_shot(cx: &mut VisualTestAppContext, dir: &Path) {
    use vile_app_core::app::Command;
    let window = cx
        .open_offscreen_window(size(px(1100.), px(760.)), |window, cx| {
            cx.new(|cx| Shell::new(model(), window, cx))
        })
        .expect("open window");
    let any: AnyWindowHandle = window.into();
    cx.run_until_parked();
    let shell = window.root(cx).expect("shell");
    cx.update_window(any, |_, window, cx| {
        shell.update(cx, |s, cx| {
            let id = s
                .model(cx)
                .view()
                .and_then(|v| v.board.as_ref())
                .and_then(|b| b.keys.get(7))
                .map(|k| k.id.clone())
                .expect("a key");
            s.dispatch(Command::EditKey(id), window, cx);
            if let Some(d) = s.keycode_overlay.dialog().cloned() {
                d.update(cx, |d, cx| d.set_text("esc", window, cx));
            }
        })
    })
    .expect("open dialog");
    cx.run_until_parked();
    cx.capture_screenshot(any).expect("layout capture");
    cx.run_until_parked();
    let name = "keycode-dialog.png";
    cx.capture_screenshot(any)
        .expect("capture")
        .save(dir.join(name))
        .expect("write png");
    println!("wrote {}", dir.join(name).display());
    cx.update_window(any, |_, window, _| window.remove_window())
        .expect("close window");
    cx.run_until_parked();
}

/// Writes `changes-sheet.png`: the changes sheet over several unsaved edits on two layers, dark.
/// The edits stay in memory; nothing is saved.
fn changes_shot(cx: &mut VisualTestAppContext, dir: &Path) {
    use vile_app_core::app::Command;
    let mut m = model();
    for (layer, key, wire) in [
        (0, 3, "KC_B"),
        (0, 9, "LCTL_T(KC_Z)"),
        (0, 14, "KC_MUTE"),
        (1, 2, "KC_F5"),
        (1, 20, "MO(3)"),
    ] {
        let id = m
            .view()
            .and_then(|v| v.board.as_ref())
            .and_then(|b| b.keys.get(key))
            .map(|k| k.id.clone())
            .expect("a key");
        m.dispatch(Command::SelectLayer(layer));
        m.dispatch(Command::ClickKey { id, toggle: false });
        m.dispatch(Command::SubmitKeycode(wire.into()));
    }
    let window = cx
        .open_offscreen_window(size(px(1100.), px(760.)), |window, cx| {
            cx.new(|cx| Shell::new(m, window, cx))
        })
        .expect("open window");
    let any: AnyWindowHandle = window.into();
    cx.run_until_parked();
    let shell = window.root(cx).expect("shell");
    cx.update_window(any, |_, window, cx| {
        shell.update(cx, |s, cx| s.dispatch(Command::OpenChanges, window, cx))
    })
    .expect("open sheet");
    cx.run_until_parked();
    cx.capture_screenshot(any).expect("layout capture");
    cx.run_until_parked();
    let name = "changes-sheet.png";
    cx.capture_screenshot(any)
        .expect("capture")
        .save(dir.join(name))
        .expect("write png");
    println!("wrote {}", dir.join(name).display());
    cx.update_window(any, |_, window, _| window.remove_window())
        .expect("close window");
    cx.run_until_parked();
}

/// Writes `shortcuts-sheet.png`: the keyboard shortcuts sheet over the board, dark.
fn shortcuts_shot(cx: &mut VisualTestAppContext, dir: &Path) {
    use vile_app_core::app::Command;
    let window = cx
        .open_offscreen_window(size(px(1100.), px(760.)), |window, cx| {
            cx.new(|cx| Shell::new(model(), window, cx))
        })
        .expect("open window");
    let any: AnyWindowHandle = window.into();
    cx.run_until_parked();
    let shell = window.root(cx).expect("shell");
    cx.update_window(any, |_, window, cx| {
        shell.update(cx, |s, cx| {
            s.dispatch(
                Command::Menu(vile_app_core::registry::CommandId::Shortcuts),
                window,
                cx,
            )
        })
    })
    .expect("open sheet");
    cx.run_until_parked();
    cx.capture_screenshot(any).expect("layout capture");
    cx.run_until_parked();
    let name = "shortcuts-sheet.png";
    cx.capture_screenshot(any)
        .expect("capture")
        .save(dir.join(name))
        .expect("write png");
    println!("wrote {}", dir.join(name).display());
    cx.update_window(any, |_, window, _| window.remove_window())
        .expect("close window");
    cx.run_until_parked();
}

/// A model with layer 1 named and selected, and its rename dialog open (the layer bar).
fn layer_bar_model() -> AppModel {
    use vile_app_core::app::Command;
    let mut m = model();
    m.dispatch(Command::SelectLayer(1));
    m.dispatch(Command::OpenRename {
        kind: "layer",
        index: 1,
    });
    m.dispatch(Command::RenameSubmit("Navigation".into()));
    m.dispatch(Command::OpenRename {
        kind: "layer",
        index: 1,
    });
    m
}
