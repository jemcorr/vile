//! Automated P3 gate tests: scripted multi-step edit/save/reopen parity and one-key edit latency.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use gpui::{Entity, TestAppContext, VisualTestContext};
use vile_app_core::app::{AppModel, Command};
use vile_app_core::settings::Settings;
use vile_desktop::menus;
use vile_desktop::startup::PLATFORM;
use vile_desktop::views::Shell;
use vile_session::Session;
use vile_session::dto::KeycodeView;

fn fixture_copy(tag: &str) -> PathBuf {
    let src = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/corne.vil");
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("p3-gate-{tag}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let dst = dir.join("corne.vil");
    std::fs::copy(src, &dst).unwrap();
    dst
}

fn mount(cx: &mut TestAppContext, path: PathBuf) -> (Entity<Shell>, &mut VisualTestContext) {
    cx.update(|cx| {
        vile_ui::text_input::bind_keys(cx);
        let (light, dark) = vile_desktop::theme::themes();
        vile_ui::theme::init(cx, light, dark, vile_ui::theme::ThemeMode::Dark);
        vile_desktop::startup::install_guards(cx);
        let b = menus::bindings(menus::current_platform(), |_| true, cx);
        cx.bind_keys(b);
    });
    let (shell, vcx) = cx.add_window_view(move |window, cx| {
        let mut session = Session::new();
        session.open_path(&path).unwrap();
        let model = AppModel::with_session(session, PLATFORM, Settings::default());
        Shell::new(model, window, cx)
    });
    vcx.run_until_parked();
    vcx.update(|window, _| window.refresh());
    vcx.run_until_parked();
    (shell, vcx)
}

fn dispatch(shell: &Entity<Shell>, cx: &mut VisualTestContext, cmd: Command) {
    shell.update_in(cx, |s, window, cx| s.dispatch(cmd, window, cx));
    cx.run_until_parked();
}

fn keycode_basic(shell: &Entity<Shell>, cx: &mut VisualTestContext, code: u16) -> KeycodeView {
    shell.read_with(cx, |s, cx| {
        s.model(cx)
            .session()
            .compose_keycode(vile_core::KeyParts::Raw { code })
            .expect("basic keycode")
    })
}

/// Relies on GPUI debug selectors (`cx.debug_bounds`), which GPUI compiles only with debug assertions.
#[cfg(debug_assertions)]
mod round_trip {
    use std::path::{Path, PathBuf};

    use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext};
    use vile_app_core::app::Command;
    use vile_app_core::registry::CommandId;
    use vile_desktop::views::Shell;
    use vile_session::Session;
    use vile_session::dto::OpDto;

    use super::{dispatch, fixture_copy, mount};

    fn sidecar_path(vil: &Path) -> PathBuf {
        PathBuf::from(format!("{}.vile.json", vil.display()))
    }

    fn refresh(cx: &mut VisualTestContext) {
        cx.run_until_parked();
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
    }

    fn show_category(shell: &Entity<Shell>, cx: &mut VisualTestContext, name: &'static str) {
        shell.update_in(cx, |s, window, cx| {
            s.picker.update(cx, |p, cx| p.show(name, window, cx));
        });
        refresh(cx);
    }

    fn click_selector(cx: &mut VisualTestContext, sel: &str) {
        let leak: &'static str = Box::leak(sel.to_string().into_boxed_str());
        let at = cx
            .debug_bounds(leak)
            .unwrap_or_else(|| panic!("{sel} is drawn"))
            .center();
        cx.simulate_click(at, Modifiers::default());
        refresh(cx);
    }

    fn wire_of(shell: &Entity<Shell>, cx: &mut VisualTestContext, key_id: &str) -> String {
        shell.read_with(cx, |s, cx| {
            let m = s.model(cx);
            m.view().unwrap().layers[m.ui.layer]
                .iter()
                .find(|c| c.id == key_id)
                .unwrap()
                .wire
                .clone()
        })
    }

    #[gpui::test]
    fn p3_gate_scripted_edit_save_reopen_round_trip(cx: &mut TestAppContext) {
        let a_path = fixture_copy("round-trip-a");
        let b_path = fixture_copy("round-trip-b");
        let (shell, cx) = mount(cx, a_path.clone());

        let keys: Vec<String> = shell.read_with(cx, |s, cx| {
            s.model(cx).view().unwrap().layers[0]
                .iter()
                .filter(|c| !c.label.is_empty())
                .take(3)
                .map(|c| c.id.clone())
                .collect()
        });
        assert_eq!(keys.len(), 3);
        let (k0, k1, k2) = (&keys[0], &keys[1], &keys[2]);
        let orig_k2 = wire_of(&shell, cx, k2);

        // 1. Select key 0 -> assign via picker category ("Basic").
        dispatch(
            &shell,
            cx,
            Command::ClickKey {
                id: k0.clone(),
                toggle: false,
            },
        );
        show_category(&shell, cx, "Basic");
        let first_tile = shell.read_with(cx, |s, cx| s.picker.read(cx).tile_names()[0].clone());
        click_selector(cx, &format!("tile-{first_tile}"));
        let w0 = wire_of(&shell, cx, k0);
        assert_eq!(w0, first_tile);

        // 2. Select key 1 -> assign via picker search.
        dispatch(
            &shell,
            cx,
            Command::ClickKey {
                id: k1.clone(),
                toggle: false,
            },
        );
        shell.update_in(cx, |s, window, cx| {
            s.picker.update(cx, |p, cx| {
                p.find_keycode(window, cx);
                p.type_query("enter", window, cx);
            });
        });
        refresh(cx);
        let second_tile = shell.read_with(cx, |s, cx| {
            s.picker
                .read(cx)
                .tile_names()
                .iter()
                .find(|n| n.as_str() == "KC_ENT")
                .cloned()
                .unwrap_or_else(|| s.picker.read(cx).tile_names()[0].clone())
        });
        click_selector(cx, &format!("tile-{second_tile}"));
        let w1 = wire_of(&shell, cx, k1);
        assert_eq!(w1, second_tile);

        // 3. Select key 2 -> compose LT1(KC_SPACE) in Layers builder and assign.
        dispatch(
            &shell,
            cx,
            Command::ClickKey {
                id: k2.clone(),
                toggle: false,
            },
        );
        show_category(&shell, cx, "Layers");
        click_selector(cx, "builder-kind");
        click_selector(cx, "builder-kind-LT");
        click_selector(cx, "builder-layer-1");
        click_selector(cx, "builder-tap");
        shell.update_in(cx, |s, window, cx| {
            s.picker
                .update(cx, |p, cx| p.type_query("KC_SPACE", window, cx));
        });
        refresh(cx);
        let spc_tile = shell.read_with(cx, |s, cx| {
            s.picker
                .read(cx)
                .tile_names()
                .iter()
                .find(|n| n.as_str() == "KC_SPACE")
                .cloned()
                .expect("KC_SPACE in tiles")
        });
        click_selector(cx, &format!("tile-{spc_tile}"));
        let expected_lt = shell.read_with(cx, |s, cx| {
            s.picker
                .read(cx)
                .builder_preview()
                .expect("LT preview")
                .wire
                .clone()
        });
        assert_eq!(expected_lt, "LT1(KC_SPACE)");
        click_selector(cx, "builder-preview");
        let w2 = wire_of(&shell, cx, k2);
        assert_eq!(w2, "LT1(KC_SPACE)");

        // Close the picker so normal board/menu actions are unobstructed.
        shell.update_in(cx, |s, window, cx| {
            s.picker.update(cx, |p, cx| p.close(window, cx));
        });
        refresh(cx);

        // 4. Undo once and redo once.
        dispatch(&shell, cx, Command::Run(CommandId::Undo));
        assert_eq!(wire_of(&shell, cx, k2), orig_k2);
        dispatch(&shell, cx, Command::Run(CommandId::Redo));
        assert_eq!(wire_of(&shell, cx, k2), w2);

        // 5. Rename layer 0.
        dispatch(
            &shell,
            cx,
            Command::OpenRename {
                kind: "layer",
                index: 0,
            },
        );
        dispatch(&shell, cx, Command::RenameSubmit("Base".into()));

        // 6. Open Changes sheet, verify review state, then confirm save.
        dispatch(&shell, cx, Command::Run(CommandId::Save));
        assert!(cx.debug_bounds("changes-sheet").is_some());
        shell.read_with(cx, |s, cx| assert!(s.model(cx).sheets.review.is_some()));
        dispatch(&shell, cx, Command::ConfirmSave);
        shell.read_with(cx, |s, cx| {
            assert!(s.model(cx).sheets.review.is_none());
            assert!(!s.model(cx).view().unwrap().dirty);
        });

        // Apply the identical OpDto sequence directly through Session on copy B.
        let mut session_b = Session::new();
        session_b.open_path(&b_path).unwrap();
        session_b
            .apply_op(OpDto::SetKeys {
                layer: 0,
                keys: vec![k0.clone()],
                keycode: w0.clone(),
            })
            .unwrap();
        session_b
            .apply_op(OpDto::SetKeys {
                layer: 0,
                keys: vec![k1.clone()],
                keycode: w1.clone(),
            })
            .unwrap();
        session_b
            .apply_op(OpDto::SetKeys {
                layer: 0,
                keys: vec![k2.clone()],
                keycode: w2.clone(),
            })
            .unwrap();
        session_b
            .apply_op(OpDto::Rename {
                kind: "layer".into(),
                index: 0,
                name: "Base".into(),
            })
            .unwrap();
        session_b.save().unwrap();

        assert_eq!(
            std::fs::read(&a_path).unwrap(),
            std::fs::read(&b_path).unwrap(),
            ".vil bytes saved from Shell must match Session byte-for-byte"
        );
        let a_sidecar = sidecar_path(&a_path);
        let b_sidecar = sidecar_path(&b_path);
        assert!(a_sidecar.exists() && b_sidecar.exists());
        assert_eq!(
            std::fs::read(&a_sidecar).unwrap(),
            std::fs::read(&b_sidecar).unwrap(),
            ".vil.vile.json sidecar bytes saved from Shell must match Session byte-for-byte"
        );

        // Reopen saved file in a fresh Session and verify clean state.
        let mut reopened = Session::new();
        let view = reopened.open_path(&a_path).unwrap();
        assert!(!view.dirty);
        assert_eq!(view.names.layers.get(&0).map(String::as_str), Some("Base"));
        let cell_wire = |id: &str| {
            view.layers[0]
                .iter()
                .find(|c| c.id == id)
                .unwrap()
                .wire
                .clone()
        };
        assert_eq!(cell_wire(k0), w0);
        assert_eq!(cell_wire(k1), w1);
        assert_eq!(cell_wire(k2), w2);
    }
}

#[gpui::test]
fn p3_gate_one_key_edit_latency_under_16ms(cx: &mut TestAppContext) {
    let path = fixture_copy("latency");
    let (shell, cx) = mount(cx, path);
    let k0 = shell.read_with(cx, |s, cx| {
        s.model(cx).view().unwrap().layers[0]
            .iter()
            .find(|c| !c.label.is_empty())
            .unwrap()
            .id
            .clone()
    });
    let kc_a = keycode_basic(&shell, cx, 4);
    let kc_b = keycode_basic(&shell, cx, 5);
    dispatch(
        &shell,
        cx,
        Command::ClickKey {
            id: k0.clone(),
            toggle: false,
        },
    );

    for i in 0..5 {
        let kc = if i % 2 == 0 { &kc_a } else { &kc_b };
        dispatch(&shell, cx, Command::Assign(kc.clone()));
    }

    let mut samples: Vec<Duration> = Vec::with_capacity(40);
    for i in 0..40 {
        let kc = if i % 2 == 0 { &kc_a } else { &kc_b };
        let start = Instant::now();
        dispatch(&shell, cx, Command::Assign(kc.clone()));
        samples.push(start.elapsed());
    }
    samples.sort_unstable();
    let p50 = samples[samples.len() / 2];
    let p95_idx = ((samples.len() as f64 * 0.95).ceil() as usize)
        .saturating_sub(1)
        .min(samples.len() - 1);
    let p95 = samples[p95_idx];
    let max = *samples.last().unwrap();
    let p95_ms = p95.as_secs_f64() * 1000.0;
    println!(
        "p3_gate_one_key_edit_latency: p50={:.2}ms p95={:.2}ms max={:.2}ms",
        p50.as_secs_f64() * 1000.0,
        p95_ms,
        max.as_secs_f64() * 1000.0,
    );
    // Debug timings on shared CI runners swing widely (53 ms and 90 ms seen against a
    // usual ~10 ms), so debug only guards against pathological regressions. The 16 ms
    // gate applies to release builds below.
    #[cfg(debug_assertions)]
    assert!(
        p95_ms < 250.0,
        "debug p95 edit latency {p95_ms:.2}ms >= 250ms"
    );
    #[cfg(not(debug_assertions))]
    assert!(
        p95_ms < 16.0,
        "release p95 edit latency {p95_ms:.2}ms >= 16ms"
    );
}
