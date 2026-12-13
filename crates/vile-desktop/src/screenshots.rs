//! `vile-app --screenshots <dir>` renders offscreen review screenshots on the macOS main thread.
//! The gallery uses `tests/fixtures/corne.vil` and simulated keyboards.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{AnyWindowHandle, AppContext as _, Context, VisualTestAppContext, Window, px, size};
use vile_app_core::app::{AppModel, Command};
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
    shoot_sized(cx, model, path, 1100., 760.);
}

fn shoot_sized(cx: &mut VisualTestAppContext, model: AppModel, path: &Path, w: f32, h: f32) {
    shoot_with_setup(cx, model, path, (w, h), 1, |_, _, _| {});
}

fn shoot_with_setup(
    cx: &mut VisualTestAppContext,
    model: AppModel,
    path: &Path,
    (w, h): (f32, f32),
    layout_frames: usize,
    setup: impl FnOnce(&mut Shell, &mut Window, &mut Context<Shell>),
) {
    let window = cx
        .open_offscreen_window(size(px(w), px(h)), |window, cx| {
            cx.new(|cx| Shell::new(model, window, cx))
        })
        .expect("open window");
    let any: AnyWindowHandle = window.into();
    cx.run_until_parked();
    let shell = window.root(cx).expect("shell");
    cx.update_window(any, |_, window, cx| {
        shell.update(cx, |shell, cx| setup(shell, window, cx));
    })
    .expect("set up scene");
    for _ in 0..layout_frames {
        cx.run_until_parked();
        cx.capture_screenshot(any).expect("layout capture");
    }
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
    for (mode, theme) in [
        (vile_ui::theme::ThemeMode::Light, "light"),
        (vile_ui::theme::ThemeMode::Dark, "dark"),
    ] {
        cx.update(|cx| vile_ui::theme::set_mode(cx, mode));
        shoot(
            &mut cx,
            profile_model(name),
            &dir.join(format!("board-rotated-{theme}.png")),
        );
        let mut max = model();
        let thumb = max
            .view()
            .and_then(|v| v.board.as_ref())
            .and_then(|b| b.keys.iter().find(|k| k.r != 0.0).map(|k| k.id.clone()))
            .unwrap_or_default();
        max.dispatch(vile_app_core::app::Command::SetBoardZoom(
            vile_app_core::settings::BoardZoom::Scale(4.0),
        ));
        shoot_with_setup(
            &mut cx,
            max,
            &dir.join(format!("corne-max-zoom-{theme}.png")),
            (1100., 760.),
            2,
            move |shell, _, cx| {
                shell.board.update(cx, |board, cx| board.reveal(&thumb, cx));
            },
        );
    }
    cx.update(|cx| vile_ui::theme::set_mode(cx, vile_ui::theme::ThemeMode::Light));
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
    apply_shots(&mut cx, dir);
    p5_shots(&mut cx, dir);
    p6_shots(&mut cx, dir);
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
    parity_shots(&mut cx, dir);
}

/// Captures workspace layouts, empty states, menus, and dialogs through the shell's command path.
fn parity_shots(cx: &mut VisualTestAppContext, dir: &Path) {
    use crate::views::journals_sheet::JournalBackend;
    use vile_app_core::journals::JournalDto;
    use vile_app_core::registry::CommandId::{
        CleanJournals, CompareKeyboard, MoveLayer, OpenKeyboard, Palette, PanelAltRepeat,
        PanelCombos, PanelKeyOverrides, PanelMacros, PanelTapDances, RenameLayer, WriteKeyboard,
    };

    struct EmptyJournals;

    impl JournalBackend for EmptyJournals {
        fn list(&self) -> Result<Vec<JournalDto>, String> {
            Ok(Vec::new())
        }

        fn trash(&self, _: &[String]) -> Result<usize, String> {
            Ok(0)
        }
    }

    let key_id = model().view().expect("Corne view").layers[0][12].id.clone();
    let inspect_override = || {
        vec![
            Command::Run(PanelKeyOverrides),
            Command::SelectField("key_override[0].trigger".into()),
        ]
    };
    for (name, commands, w, h) in [
        ("empty", vec![], 1100., 760.),
        ("combos-clean", vec![Command::Run(PanelCombos)], 1100., 760.),
        ("changes-clean", vec![Command::OpenChanges], 1100., 760.),
        ("tap-dance", vec![Command::Run(PanelTapDances)], 1100., 760.),
        (
            "alt-repeat",
            vec![Command::Run(PanelAltRepeat)],
            1100.,
            760.,
        ),
        ("small-board", vec![], 640., 540.),
        (
            "small-overrides",
            vec![Command::Run(PanelKeyOverrides)],
            640.,
            540.,
        ),
        (
            "split-overrides",
            vec![Command::Run(PanelKeyOverrides)],
            700.,
            700.,
        ),
        (
            "wide-overrides",
            vec![Command::Run(PanelKeyOverrides)],
            1792.,
            1084.,
        ),
        ("wide-combos", vec![Command::Run(PanelCombos)], 1792., 1084.),
        ("wide-macros", vec![Command::Run(PanelMacros)], 1792., 1084.),
        ("wide-tap", vec![Command::Run(PanelTapDances)], 1792., 1084.),
        ("wide-alt", vec![Command::Run(PanelAltRepeat)], 1792., 1084.),
        ("wide-inspection", inspect_override(), 1792., 1084.),
        ("standard-inspection", inspect_override(), 1100., 760.),
        ("small-inspection", inspect_override(), 640., 540.),
        ("palette", vec![Command::Menu(Palette)], 1100., 760.),
        ("layer-menu", vec![Command::LayerMenu(1)], 1100., 760.),
        ("choose-layer", vec![Command::Run(MoveLayer)], 1100., 760.),
        ("rename", vec![Command::Run(RenameLayer)], 1100., 760.),
        ("key-menu", vec![Command::MenuKey(key_id)], 1100., 760.),
        ("trigger", vec![Command::ToggleTriggers(4)], 1100., 760.),
        (
            "unsaved",
            vec![
                Command::OpenRename {
                    kind: "layer",
                    index: 1,
                },
                Command::RenameSubmit("Admin".into()),
                Command::RequestClose,
            ],
            1100.,
            760.,
        ),
        ("journals", vec![Command::Run(CleanJournals)], 1100., 760.),
        (
            "keyboard-open",
            vec![Command::Run(OpenKeyboard)],
            1100.,
            760.,
        ),
        (
            "keyboard-compare",
            vec![Command::Run(CompareKeyboard)],
            1100.,
            760.,
        ),
        (
            "keyboard-write",
            vec![Command::Run(WriteKeyboard)],
            1100.,
            760.,
        ),
    ] {
        let scene = if name == "empty" {
            AppModel::new(PLATFORM, Settings::default())
        } else {
            model()
        };
        shoot_with_setup(
            cx,
            scene,
            &dir.join(format!("{name}.png")),
            (w, h),
            3,
            |shell, window, cx| {
                shell.journals.backend = Some(Arc::new(EmptyJournals));
                for command in commands {
                    shell.dispatch(command, window, cx);
                }
            },
        );
    }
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

/// Captures `apply-review-dark.png`, `apply-review-light.png` (multi-section review with unlock
/// callout and a long device path), and `apply-hold-dark.png` (`UnlockHoldBlock` mid-countdown).
fn apply_shots(cx: &mut VisualTestAppContext, dir: &Path) {
    use crate::views::apply_sheet::{ApplyBackend, ApplyPhase};
    use vile_app_core::app::{Applying, PickerMode};
    use vile_app_core::apply_view::Run;
    use vile_apply::{
        ApplyError, Change, Counts, Progress, Review, Section, SectionChanges, UnlockKey,
        UnlockNote, Verdict,
    };
    use vile_core::Document;
    use vile_device::DeviceDescriptor;
    use vile_ui::jobs::Reporter;

    struct PreviewApplyBackend(Review);
    impl ApplyBackend for PreviewApplyBackend {
        fn review(
            &self,
            _: &str,
            _: Document,
            _: String,
            _: Option<Vec<Section>>,
        ) -> Result<Review, ApplyError> {
            Ok(self.0.clone())
        }

        fn approve(
            &self,
            _: &str,
            _: Document,
            _: String,
            _: Option<Vec<Section>>,
            _: String,
            journal_dir: PathBuf,
            _: Reporter<Progress>,
        ) -> Result<Verdict, ApplyError> {
            unreachable!("preview approve unused for {journal_dir:?}")
        }
    }

    let long_path = "IOService:/AppleARMPE/arm-io@10F00000/AppleT812xIO/usb-drd1@2280000/AppleT812xUSBXHCI/Corne-v4-long-hid-device-path-0001/IOHIDInterface";
    let sample_review = Review {
        device: DeviceDescriptor {
            path: long_path.into(),
            vendor_id: 0x4653,
            product_id: 0x0004,
            product: Some("Corne v4".into()),
            serial: Some("vial:0".into()),
            uid: Some(0x501),
            vial_protocol: Some(6),
            error: None,
            requests: 1,
        },
        summary: "3 changes across keymap and macros".into(),
        changes: vec![
            Change {
                field: "layer 0 r0c1".into(),
                section: Some(Section::Keymap),
                from: "KC_B".into(),
                to: "KC_L".into(),
                keycode: true,
                unlock: false,
            },
            Change {
                field: "layer 6 r0c0".into(),
                section: Some(Section::Keymap),
                from: "KC_TRNS".into(),
                to: "QK_BOOT".into(),
                keycode: true,
                unlock: true,
            },
            Change {
                field: "macros".into(),
                section: Some(Section::Macros),
                from: "12 bytes".into(),
                to: "24 bytes".into(),
                keycode: false,
                unlock: true,
            },
        ],
        sections: vec![
            SectionChanges {
                section: Section::Keymap,
                changes: 2,
            },
            SectionChanges {
                section: Section::Macros,
                changes: 1,
            },
        ],
        noop: false,
        conflicts: 0,
        blocked: None,
        unlock: Some(UnlockNote {
            steps: vec!["layer 6 r0c0".into(), "macros".into()],
            keys: vec![
                UnlockKey {
                    row: 0,
                    col: 0,
                    label: "r0c0 (KC_NO on layer 0)".into(),
                },
                UnlockKey {
                    row: 0,
                    col: 1,
                    label: "r0c1 (KC_B on layer 0)".into(),
                },
            ],
            keys_text: "r0c0 (KC_NO on layer 0) and r0c1 (KC_B on layer 0)".into(),
            seconds: 8.0,
            timeout_s: 30,
        }),
        digest: "ab".repeat(32),
        counts: Counts {
            reads: 420,
            writes: 0,
            unlocks: 0,
        },
    };
    let offered = sample_review.sections.clone();
    let chosen: Vec<Section> = offered.iter().map(|s| s.section).collect();

    for (mode, name) in [
        (vile_ui::theme::ThemeMode::Dark, "apply-review-dark.png"),
        (vile_ui::theme::ThemeMode::Light, "apply-review-light.png"),
    ] {
        cx.update(|cx| vile_ui::theme::set_mode(cx, mode));
        let mut m = model();
        m.dispatch(vile_app_core::app::Command::ClosePicker);
        let _ = PickerMode::Apply;
        m.sheets.applying = Some(Applying {
            path: long_path.into(),
            name: "Corne v4".into(),
        });
        let backend: Arc<dyn ApplyBackend> = Arc::new(PreviewApplyBackend(sample_review.clone()));
        let review_for_phase = sample_review.clone();
        let offered_clone = offered.clone();
        let chosen_clone = chosen.clone();

        let window = cx
            .open_offscreen_window(size(px(1100.), px(760.)), |window, cx| {
                cx.new(|cx| {
                    let mut shell = Shell::new(m, window, cx);
                    shell.apply.backend = Some(backend);
                    shell.apply.journals_dir = Some(std::env::temp_dir().join("vile-preview"));
                    shell
                })
            })
            .expect("open window");
        let any: AnyWindowHandle = window.into();
        let shell = window.root(cx).expect("shell");
        cx.update_window(any, |_, window, cx| {
            shell.update(cx, |s, cx| {
                s.apply
                    .sync(&s.overlays, &s.state, &s.board_focus, window, cx);
                if let Some(sheet) = s.apply.sheet().cloned() {
                    sheet.update(cx, |sh, cx| {
                        sh.set_phase_for_preview(
                            ApplyPhase::Review(Box::new(review_for_phase)),
                            offered_clone,
                            chosen_clone,
                            cx,
                        );
                    });
                }
            });
        })
        .expect("set apply review");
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

    cx.update(|cx| vile_ui::theme::set_mode(cx, vile_ui::theme::ThemeMode::Dark));
    let mut m = model();
    m.sheets.applying = Some(Applying {
        path: "sim:0".into(),
        name: "Corne v4".into(),
    });
    let backend: Arc<dyn ApplyBackend> = Arc::new(PreviewApplyBackend(sample_review));
    let keys = vec![
        UnlockKey {
            row: 0,
            col: 0,
            label: "r0c0 (KC_NO on layer 0)".into(),
        },
        UnlockKey {
            row: 0,
            col: 1,
            label: "r0c1 (KC_B on layer 0)".into(),
        },
    ];
    let mut run = Run::new(2);
    run.fold(Progress::Journal {
        dir: PathBuf::from("/data/journals/apply-1796401590888"),
    });
    run.fold(Progress::Hold {
        keys,
        text: "r0c0 (KC_NO on layer 0) and r0c1 (KC_B on layer 0)".into(),
        timeout_s: 30,
    });
    run.fold(Progress::Poll {
        counter: 20,
        max: 50,
    });

    let window = cx
        .open_offscreen_window(size(px(1100.), px(760.)), |window, cx| {
            cx.new(|cx| {
                let mut shell = Shell::new(m, window, cx);
                shell.apply.backend = Some(backend);
                shell.apply.journals_dir = Some(std::env::temp_dir().join("vile-preview"));
                shell
            })
        })
        .expect("open window");
    let any: AnyWindowHandle = window.into();
    let shell = window.root(cx).expect("shell");
    cx.update_window(any, |_, window, cx| {
        shell.update(cx, |s, cx| {
            s.apply
                .sync(&s.overlays, &s.state, &s.board_focus, window, cx);
            if let Some(sheet) = s.apply.sheet().cloned() {
                sheet.update(cx, |sh, cx| {
                    sh.set_phase_for_preview(ApplyPhase::Applying(run), Vec::new(), Vec::new(), cx);
                });
            }
        });
    })
    .expect("set apply hold");
    cx.run_until_parked();
    cx.capture_screenshot(any).expect("layout capture");
    cx.run_until_parked();
    let name = "apply-hold-dark.png";
    cx.capture_screenshot(any)
        .expect("capture")
        .save(dir.join(name))
        .expect("write png");
    println!("wrote {}", dir.join(name).display());
    cx.update_window(any, |_, window, _| window.remove_window())
        .expect("close window");
    cx.run_until_parked();
}

/// Captures dark-theme P5 screenshots: combos, macros, key overrides, and board combo overlays.
fn p5_shots(cx: &mut VisualTestAppContext, dir: &Path) {
    use vile_app_core::app::Command;
    use vile_app_core::registry::CommandId;
    use vile_session::dto::OpDto;

    cx.update(|cx| vile_ui::theme::set_mode(cx, vile_ui::theme::ThemeMode::Dark));

    let mut combos = model();
    combos.apply_op(
        OpDto::SetCombo {
            index: 0,
            keys: vec!["KC_Q".into(), "KC_W".into(), "KC_NO".into(), "KC_NO".into()],
            output: "KC_ESC".into(),
        },
        "Combo 0 updated",
    );
    combos.dispatch(Command::Run(CommandId::PanelCombos));
    shoot(cx, combos, &dir.join("workspace-combos-dark.png"));

    let mut macros = model();
    macros.dispatch(Command::Run(CommandId::PanelMacros));
    shoot(cx, macros, &dir.join("workspace-macros-dark.png"));

    let mut overrides = model();
    overrides.dispatch(Command::Run(CommandId::PanelKeyOverrides));
    shoot(cx, overrides, &dir.join("workspace-overrides-dark.png"));

    let mut overlays = model();
    overlays.apply_op(
        OpDto::SetCombo {
            index: 0,
            keys: vec!["KC_Q".into(), "KC_W".into(), "KC_NO".into(), "KC_NO".into()],
            output: "KC_ESC".into(),
        },
        "Combo 0 updated",
    );
    overlays.dispatch(Command::Run(CommandId::ToggleComboOverlay));
    shoot(cx, overlays, &dir.join("board-combo-overlays-dark.png"));
}

/// Captures dark-theme P6 screenshots: matrix view, knobs disclosure, and compact workspace.
fn p6_shots(cx: &mut VisualTestAppContext, dir: &Path) {
    use vile_app_core::app::Command;
    use vile_app_core::registry::CommandId;

    cx.update(|cx| vile_ui::theme::set_mode(cx, vile_ui::theme::ThemeMode::Dark));

    let mut matrix = model();
    matrix.dispatch(Command::Run(CommandId::ViewMatrix));
    shoot(cx, matrix, &dir.join("board-matrix-dark.png"));

    let mut compact = model();
    compact.dispatch(Command::Run(CommandId::PanelCombos));
    shoot_sized(
        cx,
        compact,
        &dir.join("workspace-compact-dark.png"),
        700.,
        700.,
    );

    let knobs_model = profile_model("bdn9-rev2");
    let window = cx
        .open_offscreen_window(size(px(1100.), px(760.)), |window, cx| {
            cx.new(|cx| Shell::new(knobs_model, window, cx))
        })
        .expect("open window");
    let any: AnyWindowHandle = window.into();
    let shell = window.root(cx).expect("shell");
    cx.update_window(any, |_, _, cx| {
        shell.update(cx, |s, cx| {
            s.board.update(cx, |b, cx| b.set_knobs_open(true, cx));
        });
    })
    .expect("open knobs disclosure");
    cx.run_until_parked();
    cx.capture_screenshot(any).expect("layout capture");
    cx.run_until_parked();
    let knobs_path = dir.join("board-knobs-dark.png");
    cx.capture_screenshot(any)
        .expect("capture")
        .save(&knobs_path)
        .expect("write png");
    println!("wrote {}", knobs_path.display());
    cx.update_window(any, |_, window, _| window.remove_window())
        .expect("close window");
    cx.run_until_parked();
}
