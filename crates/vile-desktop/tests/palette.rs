//! The command palette against the real registry: ordering, names, reasons, arguments and the
//! shortcut that closes it. Ported from the App-level cases of `Palette.test.ts` (the generic
//! behaviour is tested in `vile-ui` tests/palette.rs) and `lib/palette.test.ts` usage in `App`.

use std::path::PathBuf;

use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext, point, px, size};
use vile_app_core::app::{AppModel, Command};
use vile_app_core::modes::Mode;
use vile_app_core::registry::{COMMANDS, CommandId, filter_commands};
use vile_app_core::settings::{BoardView, Settings};
use vile_desktop::menus;
use vile_desktop::startup::PLATFORM;
use vile_desktop::views::palette::{Provider, texts, update_reason};
use vile_desktop::views::{AppState, Shell};
use vile_session::Session;
use vile_ui::palette::{PaletteItem, PaletteMode, PaletteProvider};

const PALETTE: &str = if cfg!(target_os = "macos") {
    "cmd-k"
} else {
    "ctrl-k"
};

/// corne.vil copied into a fresh temp dir (tests/fixtures is never written).
fn fixture_copy(tag: &str) -> PathBuf {
    let src = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/corne.vil");
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("palette-{tag}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let dst = dir.join("corne.vil");
    std::fs::copy(src, &dst).unwrap();
    dst
}

fn mount<'a>(
    cx: &'a mut TestAppContext,
    tag: &str,
    open: bool,
) -> (Entity<Shell>, &'a mut VisualTestContext) {
    let path = open.then(|| fixture_copy(tag));
    cx.update(|cx| {
        vile_ui::text_input::bind_keys(cx);
        let (light, dark) = vile_desktop::theme::themes();
        vile_ui::theme::init(cx, light, dark, vile_ui::theme::ThemeMode::Dark);
        vile_desktop::startup::install_guards(cx);
        let b = menus::bindings(menus::current_platform(), |_| true, cx);
        cx.bind_keys(b);
        menus::install_handlers(cx);
    });
    cx.add_window_view(move |window, cx| {
        let mut session = Session::new();
        if let Some(path) = &path {
            session.open_path(path).unwrap();
        }
        let model = AppModel::with_session(session, PLATFORM, Settings::default());
        Shell::new(model, window, cx)
    })
}

fn open_palette(shell: &Entity<Shell>, cx: &mut VisualTestContext) {
    cx.simulate_keystrokes(PALETTE);
    cx.run_until_parked();
    assert!(shell.read_with(cx, |s, _| s.palette_open()));
}

fn palette_open(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> bool {
    shell.read_with(cx, |s, _| s.palette_open())
}

fn mode(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> Mode {
    shell.read_with(cx, |s, cx| s.model(cx).ui.mode)
}

fn notice(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> Option<String> {
    let p = shell.read_with(cx, |s, _| s.palette_view()).unwrap();
    p.read_with(cx, |p, _| p.notice().map(|n| n.to_string()))
}

fn ids(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> Vec<String> {
    let p = shell.read_with(cx, |s, _| s.palette_view()).unwrap();
    p.read_with(cx, |p, _| {
        p.item_ids().iter().map(|i| i.to_string()).collect()
    })
}

/// The items the provider offers for `query` right now.
fn items(shell: &Entity<Shell>, cx: &mut VisualTestContext, query: &str) -> Vec<PaletteItem> {
    let state: Entity<AppState> = shell.read_with(cx, |s, _| s.state.clone());
    let weak = shell.downgrade();
    cx.update(|_, cx| Provider { state, shell: weak }.items(query, cx))
}

fn item(items: &[PaletteItem], id: CommandId) -> PaletteItem {
    items
        .iter()
        .find(|i| i.id.as_ref() == id.id())
        .unwrap_or_else(|| panic!("no item {}", id.id()))
        .clone()
}

fn layer_count(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> usize {
    shell.read_with(cx, |s, cx| s.model(cx).view().unwrap().layer_count)
}

fn layer(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> usize {
    shell.read_with(cx, |s, cx| s.model(cx).ui.layer)
}

/// App.svelte: `filterCommands` ordering, as the palette lists it.
#[gpui::test]
fn the_list_follows_filter_commands_order(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "order", true);
    open_palette(&shell, cx);
    let all: Vec<String> = COMMANDS.iter().map(|c| c.id.id().to_string()).collect();
    assert_eq!(ids(&shell, cx), all);
    cx.simulate_input("open");
    let want: Vec<String> = filter_commands("open", COMMANDS)
        .iter()
        .map(|c| c.id.id().to_string())
        .collect();
    assert_eq!(ids(&shell, cx), want);
    // Prefix matches come first: "Open a layout", then "Open from keyboard…".
    assert_eq!(&want[..2], ["open", "openKeyboard"]);
    cx.simulate_input("zzzz");
    assert!(ids(&shell, cx).is_empty());
}

/// App.svelte: the real command names and shortcut hints.
#[gpui::test]
fn items_carry_the_registry_titles_and_shortcut_hints(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "names", true);
    let all = items(&shell, cx, "");
    assert_eq!(all.len(), COMMANDS.len());
    for (item, c) in all.iter().zip(COMMANDS) {
        assert_eq!(item.id.as_ref(), c.id.id());
        assert_eq!(item.label.as_ref(), c.title);
    }
    assert_eq!(item(&all, CommandId::Open).label.as_ref(), "Open file…");
    assert_eq!(
        item(&all, CommandId::OpenKeyboard).label.as_ref(),
        "Open from keyboard…"
    );
    let save = if cfg!(target_os = "macos") {
        "cmd-s"
    } else {
        "ctrl-s"
    };
    let hint = item(&all, CommandId::Save).hint.expect("save hint");
    assert_eq!(hint, [save.to_string()]);
    assert!(item(&all, CommandId::Open).hint.is_some());
    assert!(item(&all, CommandId::CheckUpdates).hint.is_none());
}

/// App.svelte: `commandReason` and `updateReason` shown as disabled reasons.
#[gpui::test]
fn disabled_reasons_follow_the_model(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "reasons-none", false);
    let none = items(&shell, cx, "");
    for id in [CommandId::Save, CommandId::ZoomIn, CommandId::GoToLayer] {
        assert_eq!(
            item(&none, id).disabled_reason.as_deref(),
            Some("Open a layout first"),
            "{id:?}"
        );
    }
    for id in [CommandId::Open, CommandId::ThemeDark, CommandId::Shortcuts] {
        assert!(item(&none, id).disabled_reason.is_none(), "{id:?}");
    }
    assert_eq!(
        item(&none, CommandId::RestartToUpdate)
            .disabled_reason
            .as_deref(),
        Some("No update is ready")
    );
    assert_eq!(
        update_reason(CommandId::RestartToUpdate),
        "No update is ready"
    );
    assert_eq!(update_reason(CommandId::CheckUpdates), "");

    let (shell, cx) = mount(cx, "reasons-doc", true);
    let some = items(&shell, cx, "");
    assert!(item(&some, CommandId::Save).disabled_reason.is_none());
    assert_eq!(
        item(&some, CommandId::Undo).disabled_reason.as_deref(),
        Some("Nothing to undo")
    );
    assert_eq!(
        item(&some, CommandId::EditKey).disabled_reason.as_deref(),
        Some("Select a key first")
    );
    assert_eq!(
        item(&some, CommandId::DiffDevice)
            .disabled_reason
            .as_deref(),
        Some("Read the keyboard first")
    );
}

/// vitest: components/Palette.test.ts "keeps disabled commands reachable and reports the reason instead of running them"
/// With the real registry and no layout open: the reason is "Open a layout first".
#[gpui::test]
fn enter_on_save_without_a_layout_shows_open_a_layout_first(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "reason-enter", false);
    open_palette(&shell, cx);
    cx.simulate_input("save");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(palette_open(&shell, cx));
    assert_eq!(notice(&shell, cx).as_deref(), Some("Open a layout first"));
    assert_eq!(mode(&shell, cx), Mode::Palette);
    cx.simulate_keystrokes("down");
    assert_eq!(notice(&shell, cx), None);
}

/// vitest: components/Palette.test.ts "does not run a disabled command when its row is clicked"
#[gpui::test]
fn clicking_a_disabled_row_reports_the_reason_and_runs_nothing(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "reason-click", false);
    open_palette(&shell, cx);
    cx.simulate_input("save");
    let panel = cx.debug_bounds("overlay-panel").expect("panel");
    // The list sits below the input: click down the panel until a row takes the click.
    let x = panel.center().x;
    let mut y = panel.top() + gpui::px(20.);
    while notice(&shell, cx).is_none() && y < panel.bottom() {
        cx.simulate_click(point(x, y), Modifiers::default());
        cx.run_until_parked();
        y += gpui::px(8.);
    }
    assert_eq!(notice(&shell, cx).as_deref(), Some("Open a layout first"));
    assert!(palette_open(&shell, cx));
    assert_eq!(mode(&shell, cx), Mode::Palette);
}

#[gpui::test]
fn palette_starts_at_ten_percent_with_room_for_results(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "upper-centre", true);
    for height in [540., 760.] {
        cx.simulate_resize(size(px(640.), px(height)));
        open_palette(&shell, cx);
        let panel = cx.debug_bounds("overlay-panel").expect("panel");
        let rows = cx.debug_bounds("palette-rows").expect("visible results");
        assert_eq!(panel.top(), px(height * 0.1));
        assert_eq!(panel.size.width, px(560.));
        assert!(panel.size.height <= px(height * 0.7));
        assert!(rows.size.height >= px(120.) && rows.bottom() < panel.bottom());
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
    }
}

// vitest-skip: components/Palette.test.ts "scrolls the active row into view as arrow keys move it" the list is `vile_ui::list::VirtualList::scroll_to_reveal`, tested in vile-ui tests/list.rs

/// vitest: components/Palette.test.ts "shows the shortcut help hint in the footer"
#[test]
fn the_footer_names_the_shortcuts_sheet_shortcut() {
    let t = texts();
    assert_eq!(t.footer.as_ref(), "All shortcuts ·");
    let key = if cfg!(target_os = "macos") {
        "cmd-/"
    } else {
        "ctrl-/"
    };
    assert_eq!(t.footer_keys, Some(vec![key.to_string()]));
}

/// vitest: components/Palette.test.ts "closes when its own shortcut is pressed again"
#[gpui::test]
fn the_palette_shortcut_closes_it_again_without_running_anything(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "again", true);
    open_palette(&shell, cx);
    let before = shell.read_with(cx, |s, cx| s.model(cx).settings.clone());
    cx.simulate_keystrokes(PALETTE);
    cx.run_until_parked();
    assert!(!palette_open(&shell, cx));
    assert_eq!(mode(&shell, cx), Mode::Normal);
    assert_eq!(
        shell.read_with(cx, |s, cx| s.model(cx).settings.clone()),
        before
    );
    // And it opens again.
    open_palette(&shell, cx);
    assert_eq!(mode(&shell, cx), Mode::Palette);
}

/// The same shortcut also closes the palette while it asks for an argument.
#[gpui::test]
fn the_palette_shortcut_closes_the_argument_stage(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "again-arg", true);
    open_palette(&shell, cx);
    cx.simulate_input("Layer: go to");
    cx.simulate_keystrokes("enter");
    let p = shell.read_with(cx, |s, _| s.palette_view()).unwrap();
    p.read_with(cx, |p, _| assert_eq!(p.mode(), PaletteMode::Arg));
    cx.simulate_keystrokes(PALETTE);
    cx.run_until_parked();
    assert!(!palette_open(&shell, cx));
    assert_eq!(mode(&shell, cx), Mode::Normal);
}

/// App.svelte: `parseLayerArg` and the layer error text, through the palette's argument stage.
#[gpui::test]
fn go_to_layer_asks_for_a_number_and_goes_there(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "goto", true);
    let n = layer_count(&shell, cx);
    assert!(n > 3);
    open_palette(&shell, cx);
    cx.simulate_input("Layer: go to");
    assert_eq!(
        ids(&shell, cx).first().map(String::as_str),
        Some("goToLayer")
    );
    cx.simulate_keystrokes("enter");
    let p = shell.read_with(cx, |s, _| s.palette_view()).unwrap();
    p.read_with(cx, |p, _| assert_eq!(p.mode(), PaletteMode::Arg));

    cx.simulate_input(&n.to_string());
    cx.simulate_keystrokes("enter");
    let want = format!("enter a layer number from 0 to {}", n - 1);
    p.read_with(cx, |p, _| {
        assert_eq!(p.error().map(|e| e.to_string()), Some(want.clone()));
    });
    assert!(palette_open(&shell, cx));
    assert_eq!(layer(&shell, cx), 0);

    cx.simulate_keystrokes(&vec!["backspace"; n.to_string().len()].join(" "));
    cx.simulate_input("2");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(!palette_open(&shell, cx));
    assert_eq!(mode(&shell, cx), Mode::Normal);
    assert_eq!(layer(&shell, cx), 2);
}

/// App.svelte: `parseLayerArg` rules in the argument's validator.
#[gpui::test]
fn the_layer_argument_validator_matches_parse_layer_arg(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "validate", true);
    let n = layer_count(&shell, cx);
    let all = items(&shell, cx, "");
    let spec = item(&all, CommandId::GoToLayer).needs_arg.expect("arg");
    assert_eq!(
        spec.placeholder.as_ref(),
        format!("Layer number (0 to {})", n - 1)
    );
    let ok = |t: &str| (spec.validate)(t).map_err(|e| e.to_string());
    assert_eq!(ok("0"), Ok("0".into()));
    assert_eq!(ok(" 3 "), Ok("3".into()));
    assert_eq!(ok(&(n - 1).to_string()), Ok((n - 1).to_string()));
    let err = Err(format!("enter a layer number from 0 to {}", n - 1));
    for bad in [
        "",
        " ",
        "-1",
        "1.5",
        "a",
        &n.to_string(),
        "99999999999999999999",
    ] {
        assert_eq!(ok(bad), err, "{bad:?}");
    }
}

/// Running a palette item closes palette mode first, then runs the command.
#[gpui::test]
fn running_a_command_leaves_palette_mode_and_runs_it(cx: &mut TestAppContext) {
    let (shell, cx) = mount(cx, "run", true);
    open_palette(&shell, cx);
    cx.simulate_input("matrix");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(!palette_open(&shell, cx));
    assert_eq!(mode(&shell, cx), Mode::Normal);
    assert_eq!(
        shell.read_with(cx, |s, cx| s.model(cx).settings.board_view),
        BoardView::Matrix
    );
    // The model is back in normal mode: a dispatch works as usual.
    shell.update_in(cx, |s, window, cx| {
        s.dispatch(Command::Run(CommandId::ViewKeyboard), window, cx)
    });
    assert_eq!(
        shell.read_with(cx, |s, cx| s.model(cx).settings.board_view),
        BoardView::Keyboard
    );
}
