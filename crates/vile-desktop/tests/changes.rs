//! The changes sheet, save / save as / open and the unsaved guard. Native dialogs are answered
//! through GPUI's test platform (`simulate_new_path_selection`, `simulate_path_prompt_response`),
//! which queues the prompts the effects open.

use std::path::{Path, PathBuf};

use gpui::{Entity, TestAppContext, VisualTestContext};
use vile_app_core::app::{AppModel, Command, Effect, Guarded};
use vile_app_core::changes::ChangeJump;
use vile_app_core::registry::CommandId;
use vile_app_core::settings::Settings;
use vile_desktop::startup::PLATFORM;
use vile_desktop::views::Shell;
use vile_desktop::views::changes_sheet::sheet_state;
use vile_session::{OpDto, Session};

const SAVE: &str = if cfg!(target_os = "macos") {
    "cmd-s"
} else {
    "ctrl-s"
};
const SAVE_AS: &str = if cfg!(target_os = "macos") {
    "cmd-shift-s"
} else {
    "ctrl-shift-s"
};
const OPEN: &str = if cfg!(target_os = "macos") {
    "cmd-o"
} else {
    "ctrl-o"
};

fn fixture_copy(tag: &str) -> PathBuf {
    let src = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/corne.vil");
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("changes-{tag}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let dst = dir.join("corne.vil");
    std::fs::copy(src, &dst).unwrap();
    dst
}

fn mount<'a>(
    cx: &'a mut TestAppContext,
    path: &Path,
) -> (Entity<Shell>, &'a mut VisualTestContext) {
    static SIM: std::sync::Once = std::sync::Once::new();
    SIM.call_once(|| {
        vile_device::worker::install(Box::new(|| {
            vile_apply::backend::sim(&vile_desktop::backend::default_sim_spec())
        }))
        .unwrap();
    });
    let path = path.to_path_buf();
    cx.update(|cx| {
        vile_ui::text_input::bind_keys(cx);
        let (light, dark) = vile_desktop::theme::themes();
        vile_ui::theme::init(cx, light, dark, vile_ui::theme::ThemeMode::Dark);
        vile_desktop::startup::install_guards(cx);
        let b =
            vile_desktop::menus::bindings(vile_desktop::menus::current_platform(), |_| true, cx);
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

fn key(shell: &Entity<Shell>, cx: &mut VisualTestContext, k: &str) {
    shell.update_in(cx, |s, window, cx| window.focus(&s.board_focus, cx));
    cx.simulate_keystrokes(k);
    cx.run_until_parked();
}

/// A layer-0 key and the keycode the edit gives it.
fn target(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> (String, String) {
    shell.read_with(cx, |s, cx| {
        let cell = s.model(cx).view().unwrap().layers[0]
            .iter()
            .find(|c| !c.label.is_empty() && c.wire != "KC_B")
            .unwrap()
            .clone();
        (cell.id, "KC_B".into())
    })
}

/// Edits one key through the app (click, then submit a keycode).
fn edit(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> String {
    let (id, wire) = target(shell, cx);
    dispatch(
        shell,
        cx,
        Command::ClickKey {
            id: id.clone(),
            toggle: false,
        },
    );
    dispatch(shell, cx, Command::SubmitKeycode(wire));
    assert!(dirty(shell, cx), "the edit made the document dirty");
    id
}

fn dirty(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> bool {
    shell.read_with(cx, |s, cx| s.model(cx).view().unwrap().dirty)
}

fn sheet_open(cx: &mut VisualTestContext) -> bool {
    cx.debug_bounds("changes-sheet").is_some()
}

fn heading(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> String {
    shell.read_with(cx, |s, cx| sheet_state(s.model(cx)).unwrap().heading)
}

#[gpui::test]
fn edit_review_jump_save_and_reopen(cx: &mut TestAppContext) {
    let path = fixture_copy("save");
    let (shell, cx) = mount(cx, &path);
    let id = edit(&shell, cx);
    let count = shell.read_with(cx, |s, cx| s.model(cx).count_text());
    assert!(count.contains('1'), "count shows the change: {count}");
    dispatch(&shell, cx, Command::OpenChanges);
    assert!(sheet_open(cx));
    assert_eq!(heading(&shell, cx), "1 change");
    let jump = shell.read_with(cx, |s, cx| {
        let st = sheet_state(s.model(cx)).unwrap();
        let g = &st.groups[0];
        g.chips.iter().chain(&g.rows).find_map(|r| r.jump.clone())
    });
    let jump = jump.expect("the change row jumps");
    assert!(
        matches!(&jump, ChangeJump::Keys { layer: 0, key_ids } if key_ids.contains(&id)),
        "{jump:?}"
    );
    let selector = shell.read_with(cx, |s, cx| {
        let st = sheet_state(s.model(cx)).unwrap();
        let g = &st.groups[0];
        let r = g.chips.iter().chain(&g.rows).next().unwrap();
        format!("change-{}", r.id)
    });
    let b = cx
        .debug_bounds(Box::leak(selector.into_boxed_str()))
        .expect("row");
    cx.simulate_click(b.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    assert!(!sheet_open(cx), "a jump closes the sheet");
    shell.read_with(cx, |s, cx| {
        assert_eq!(s.model(cx).ui.selection, vec![id.clone()])
    });

    // ⌘S opens the review with the save button focused; ⌘S again saves.
    key(&shell, cx, SAVE);
    assert!(sheet_open(cx));
    let focused = shell.update_in(cx, |s, window, cx| {
        s.changes
            .sheet()
            .unwrap()
            .read(cx)
            .save_focus
            .is_focused(window)
    });
    assert!(focused, "Save is focused");
    cx.simulate_keystrokes(SAVE);
    cx.run_until_parked();
    assert!(!sheet_open(cx));
    assert!(!dirty(&shell, cx));

    // The bytes equal the same edit saved through the session directly.
    let reference = fixture_copy("save-ref");
    let mut session = Session::new();
    session.open_path(&reference).unwrap();
    session
        .apply_op(OpDto::SetKeys {
            layer: 0,
            keys: vec![id],
            keycode: "KC_B".into(),
        })
        .unwrap();
    session.save().unwrap();
    assert_eq!(
        std::fs::read(&path).unwrap(),
        std::fs::read(&reference).unwrap()
    );
    let mut reopened = Session::new();
    let view = reopened.open_path(&path).unwrap();
    assert!(
        !view.dirty && view.diff.is_empty(),
        "reopen shows no changes"
    );
}

/// vitest: App.test.ts "desktop editing workflow > explains an empty sheet and an up-to-date file"
#[gpui::test]
fn explains_an_empty_sheet_and_an_up_to_date_file(cx: &mut TestAppContext) {
    let path = fixture_copy("empty");
    let (shell, cx) = mount(cx, &path);
    dispatch(&shell, cx, Command::OpenChanges);
    let st = shell.read_with(cx, |s, cx| sheet_state(s.model(cx)).unwrap());
    assert_eq!(st.empty, "Everything matches the last save.");
    assert_eq!(st.disabled_reason, "No unsaved changes");
    assert_eq!(st.consequence, "corne.vil is up to date.");
    // Opened from the count: the sheet, not Save, has focus.
    let focused = shell.update_in(cx, |s, window, cx| {
        s.changes
            .sheet()
            .unwrap()
            .read(cx)
            .sheet_focus
            .is_focused(window)
    });
    assert!(focused);
}

fn other_file(tag: &str) -> PathBuf {
    let p = fixture_copy(tag);
    let mut s = Session::new();
    s.open_path(&p).unwrap();
    s.apply_op(OpDto::SetKeys {
        layer: 1,
        keys: vec![s.view().unwrap().layers[1][0].id.clone()],
        keycode: "KC_Z".into(),
    })
    .unwrap();
    s.save().unwrap();
    p
}

fn current_path(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> String {
    shell.read_with(cx, |s, cx| {
        s.model(cx).view().unwrap().path.clone().unwrap()
    })
}

fn unsaved(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> Option<Guarded> {
    shell.read_with(cx, |s, cx| s.model(cx).sheets.unsaved)
}

fn click(cx: &mut VisualTestContext, id: &'static str) {
    let b = cx.debug_bounds(id).unwrap_or_else(|| panic!("{id}"));
    cx.simulate_click(b.center(), gpui::Modifiers::default());
    cx.run_until_parked();
}

#[gpui::test]
fn open_with_unsaved_changes_cancel_keeps_state(cx: &mut TestAppContext) {
    let path = fixture_copy("open-cancel");
    let (shell, cx) = mount(cx, &path);
    edit(&shell, cx);
    key(&shell, cx, OPEN);
    assert_eq!(unsaved(&shell, cx), Some(Guarded::Open));
    assert!(cx.debug_bounds("unsaved-dialog").is_some());
    assert!(!cx.did_prompt_for_paths());
    click(cx, "unsaved-cancel");
    assert_eq!(unsaved(&shell, cx), None);
    assert!(cx.debug_bounds("unsaved-dialog").is_none());
    assert!(dirty(&shell, cx));
    assert!(!cx.did_prompt_for_paths());
}

#[gpui::test]
fn open_with_unsaved_changes_discard_opens(cx: &mut TestAppContext) {
    // Opening the file refreshes its definition on a dedicated worker thread.
    cx.executor().allow_parking();
    let path = fixture_copy("open-discard");
    let other = other_file("open-discard-other");
    let before = std::fs::read(&path).unwrap();
    let (shell, cx) = mount(cx, &path);
    edit(&shell, cx);
    key(&shell, cx, OPEN);
    click(cx, "unsaved-discard");
    assert!(cx.did_prompt_for_paths());
    let o = other.clone();
    cx.simulate_path_prompt_response(move |_| Some(vec![o]));
    cx.run_until_parked();
    assert_eq!(current_path(&shell, cx), other.display().to_string());
    assert!(!dirty(&shell, cx));
    assert_eq!(
        std::fs::read(&path).unwrap(),
        before,
        "discard wrote nothing"
    );
}

#[gpui::test]
fn open_with_unsaved_changes_save_saves_then_opens(cx: &mut TestAppContext) {
    // Opening the file refreshes its definition on a dedicated worker thread.
    cx.executor().allow_parking();
    let path = fixture_copy("open-save");
    let other = other_file("open-save-other");
    let before = std::fs::read(&path).unwrap();
    let (shell, cx) = mount(cx, &path);
    edit(&shell, cx);
    key(&shell, cx, OPEN);
    click(cx, "unsaved-save");
    assert!(sheet_open(cx), "Review and save opens the review");
    click(cx, "review-save");
    assert_ne!(std::fs::read(&path).unwrap(), before, "saved");
    assert!(cx.did_prompt_for_paths(), "then the open dialog");
    let o = other.clone();
    cx.simulate_path_prompt_response(move |_| Some(vec![o]));
    cx.run_until_parked();
    assert_eq!(current_path(&shell, cx), other.display().to_string());
}

#[gpui::test]
fn save_as_writes_the_new_path(cx: &mut TestAppContext) {
    let path = fixture_copy("save-as");
    let before = std::fs::read(&path).unwrap();
    let (shell, cx) = mount(cx, &path);
    edit(&shell, cx);
    key(&shell, cx, SAVE_AS);
    assert!(sheet_open(cx));
    shell.read_with(cx, |s, cx| {
        assert_eq!(sheet_state(s.model(cx)).unwrap().primary, "Save as…")
    });
    click(cx, "review-save");
    let new = path.with_file_name("copy.vil");
    let n = new.clone();
    cx.simulate_new_path_selection(move |_| Some(n));
    cx.run_until_parked();
    assert!(!sheet_open(cx));
    assert!(new.exists());
    assert_eq!(
        std::fs::read(&path).unwrap(),
        before,
        "the old file is untouched"
    );
    assert_eq!(current_path(&shell, cx), new.display().to_string());
}

#[gpui::test]
fn canceling_save_as_keeps_the_pending_open_until_the_save_succeeds(cx: &mut TestAppContext) {
    let path = fixture_copy("save-as-cancel");
    let (shell, cx) = mount(cx, &path);
    edit(&shell, cx);
    key(&shell, cx, OPEN);
    click(cx, "unsaved-save");
    dispatch(&shell, cx, Command::ReviewSaveAs);
    click(cx, "review-save");
    cx.simulate_new_path_selection(|_| None);
    cx.run_until_parked();

    assert!(dirty(&shell, cx));
    assert!(sheet_open(cx));
    assert!(!cx.did_prompt_for_paths());

    click(cx, "review-save");
    let target = path.with_file_name("copy.vil");
    let picked = target.clone();
    cx.simulate_new_path_selection(move |_| Some(picked));
    cx.run_until_parked();
    assert!(target.exists());
    assert!(cx.did_prompt_for_paths());
}

#[test]
fn save_as_rechecks_the_document_after_a_definition_refresh() {
    let path = fixture_copy("save-as-stale");
    let (mut session, target) = (Session::new(), path.with_file_name("copy.vil"));
    session.open_path(&path).unwrap();
    let mut model = AppModel::with_session(session, PLATFORM, Settings::default());
    let [Effect::RefreshDefinition { request: refresh }] = model.start()[..] else {
        panic!("expected a definition refresh at startup");
    };
    model.dispatch(Command::Run(CommandId::SaveAs));
    let request = model
        .dispatch(Command::ConfirmSave)
        .into_iter()
        .find_map(|effect| match effect {
            Effect::PickSavePath { request, .. } => Some(request),
            _ => None,
        })
        .unwrap();

    let (editor, _) = vile_core::Editor::open(&path).unwrap();
    let board = vile_core::Board::matrix(editor.doc());
    model.on_definition_refreshed(refresh, |s| s.attach_board(board, None));
    model.dispatch(Command::SavePicked {
        request,
        path: Some(target.clone()),
    });

    assert!(!target.exists());
    assert!(!model.busy());
    let review = model.sheets.review.unwrap();
    assert!(review.error.contains("document changed"));
}

#[gpui::test]
fn export_does_not_write_after_the_document_identity_changes(cx: &mut TestAppContext) {
    let path = fixture_copy("export-stale");
    let (shell, cx) = mount(cx, &path);
    dispatch(&shell, cx, Command::Run(CommandId::ExportPng));
    let revision = shell.read_with(cx, |s, cx| s.model(cx).view().unwrap().revision);
    shell.update(cx, |s, cx| {
        s.later(cx, |model| {
            model.ui.generation += 1;
            Vec::new()
        });
    });
    cx.run_until_parked();
    let target = path.with_file_name("layers.png");
    let picked = target.clone();
    cx.simulate_new_path_selection(move |_| Some(picked));
    cx.run_until_parked();

    assert!(!target.exists());
    shell.read_with(cx, |s, cx| {
        let model = s.model(cx);
        assert!(!model.busy());
        assert_eq!(model.view().unwrap().revision, revision);
    });
}

#[cfg(unix)]
#[gpui::test]
fn a_save_error_keeps_the_sheet(cx: &mut TestAppContext) {
    use std::os::unix::fs::PermissionsExt;
    let path = fixture_copy("readonly");
    let dir = path.parent().unwrap().to_path_buf();
    let (shell, cx) = mount(cx, &path);
    edit(&shell, cx);
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
    key(&shell, cx, SAVE);
    click(cx, "review-save");
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(sheet_open(cx), "the sheet stays open");
    let st = shell.read_with(cx, |s, cx| sheet_state(s.model(cx)).unwrap());
    assert!(!st.error.is_empty());
    assert!(st.save_elsewhere);
    assert_eq!(st.primary, "Refresh review");
    assert!(cx.debug_bounds("changes-error").is_some());
    assert!(dirty(&shell, cx));
}

#[gpui::test]
fn close_with_unsaved_changes_asks_first(cx: &mut TestAppContext) {
    let path = fixture_copy("close");
    let (shell, cx) = mount(cx, &path);
    edit(&shell, cx);
    shell.update_in(cx, |s, window, cx| s.request_close(false, window, cx));
    cx.run_until_parked();
    assert_eq!(unsaved(&shell, cx), Some(Guarded::Close));
    let text = cx.debug_bounds("unsaved-dialog").map(|_| ()).and_then(|_| {
        shell.read_with(cx, |s, cx| {
            s.model(cx).sheets.unsaved.map(|a| {
                vile_desktop::views::changes_sheet::unsaved_texts(a, s.model(cx).has_drafts())
            })
        })
    });
    assert_eq!(
        text,
        Some((
            "Keep the pending changes?",
            "The current layout has unsaved changes.",
            "Discard and close"
        ))
    );
    click(cx, "unsaved-cancel");
    assert!(shell.read_with(cx, |s, _| !s.quitting));
}

#[gpui::test]
fn clean_save_shortcut_closes_with_escape_and_jump_reveals_on_board(cx: &mut TestAppContext) {
    let path = fixture_copy("clean-esc");
    let (shell, cx) = mount(cx, &path);
    // Open Changes sheet via Cmd/Ctrl+S when there are no unsaved changes (Save disabled).
    key(&shell, cx, SAVE);
    assert!(sheet_open(cx));
    key(&shell, cx, "escape");
    assert!(
        !sheet_open(cx),
        "Escape must close even when Save is disabled"
    );

    // Edit a key, zoom in, open Changes, and click the change chip: reveals and focuses board.
    let _id = edit(&shell, cx);
    dispatch(
        &shell,
        cx,
        Command::SetBoardZoom(vile_app_core::settings::BoardZoom::Scale(2.5)),
    );
    key(&shell, cx, SAVE);
    assert!(sheet_open(cx));
    let selector = shell.read_with(cx, |s, cx| {
        let st = sheet_state(s.model(cx)).unwrap();
        let g = &st.groups[0];
        let r = g.chips.iter().chain(&g.rows).next().unwrap();
        format!("change-{}", r.id)
    });
    click(cx, Box::leak(selector.into_boxed_str()));
    assert!(!sheet_open(cx));
    let board_focused = shell.read_with(cx, |s, _| s.board_focus.clone());
    assert!(cx.update(|w, _| board_focused.is_focused(w)));
}
