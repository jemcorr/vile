//! Clean-up journals sheet tests, ported from `app/src/components/JournalsSheet.test.ts`
//! against a fake [`JournalBackend`] (no writes to the real Trash or real app data dir).

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext};
use vile_app_core::app::{AppModel, Command};
use vile_app_core::journals::JournalDto;
use vile_app_core::registry::CommandId;
use vile_app_core::settings::Settings;
use vile_desktop::menus;
use vile_desktop::startup::PLATFORM;
use vile_desktop::views::Shell;
use vile_desktop::views::journals_sheet::{
    INTERRUPTED_WARNING, JournalBackend, format_size, format_when,
};
use vile_session::Session;

const DAY: u64 = 24 * 60 * 60 * 1000;
const NOW: u64 = 1_800_000_000_000;

fn journal(name: &str, created_ms: u64, finished: bool, bytes: u64, readable: bool) -> JournalDto {
    JournalDto {
        name: name.into(),
        created_ms,
        product: if readable {
            "Corne v4".into()
        } else {
            "Unreadable journal".into()
        },
        uid: "501".into(),
        steps: 2,
        finished,
        bytes,
        readable,
    }
}

fn recent() -> JournalDto {
    journal("apply-3", NOW - 2 * DAY, true, 2048, true)
}

fn old_done() -> JournalDto {
    journal("apply-2", NOW - 40 * DAY, true, 300 * 1024, true)
}

fn old_interrupted() -> JournalDto {
    journal("apply-1", NOW - 50 * DAY, false, 3 * 1024 * 1024, true)
}

#[derive(Default)]
struct FakeState {
    lists: VecDeque<Result<Vec<JournalDto>, String>>,
    trash_result: Option<Result<usize, String>>,
    list_calls: usize,
    trashed: Vec<Vec<String>>,
}

struct FakeJournals(Arc<Mutex<FakeState>>);

impl FakeJournals {
    fn with_lists(
        lists: Vec<Result<Vec<JournalDto>, String>>,
    ) -> (Arc<Self>, Arc<Mutex<FakeState>>) {
        let state = Arc::new(Mutex::new(FakeState {
            lists: lists.into(),
            trash_result: None,
            list_calls: 0,
            trashed: Vec::new(),
        }));
        (Arc::new(Self(state.clone())), state)
    }
}

impl JournalBackend for FakeJournals {
    fn list(&self) -> Result<Vec<JournalDto>, String> {
        let mut s = self.0.lock().unwrap();
        s.list_calls += 1;
        s.lists.pop_front().unwrap_or_else(|| Ok(Vec::new()))
    }

    fn trash(&self, names: &[String]) -> Result<usize, String> {
        let mut s = self.0.lock().unwrap();
        s.trashed.push(names.to_vec());
        s.trash_result.take().unwrap_or(Ok(names.len()))
    }
}

fn mount(
    cx: &mut TestAppContext,
    backend: Arc<dyn JournalBackend>,
) -> (Entity<Shell>, &mut VisualTestContext) {
    cx.executor().allow_parking();
    cx.update(|cx| {
        vile_ui::text_input::bind_keys(cx);
        let (light, dark) = vile_desktop::theme::themes();
        vile_ui::theme::init(cx, light, dark, vile_ui::theme::ThemeMode::Dark);
        vile_desktop::startup::install_guards(cx);
        let b = menus::bindings(menus::current_platform(), |_| true, cx);
        cx.bind_keys(b);
        menus::install_handlers(cx);
    });
    let (shell, vcx) = cx.add_window_view(move |window, cx| {
        let model = AppModel::with_session(Session::new(), PLATFORM, Settings::default());
        let mut shell = Shell::new(model, window, cx);
        shell.journals.backend = Some(backend);
        shell.journals.now_ms = Some(NOW);
        shell
    });
    vcx.run_until_parked();
    vcx.update(|window, _| window.refresh());
    vcx.run_until_parked();
    (shell, vcx)
}

fn open_sheet(shell: &Entity<Shell>, cx: &mut VisualTestContext) {
    shell.update_in(cx, |s, window, cx| {
        s.dispatch(Command::Run(CommandId::CleanJournals), window, cx);
    });
    wait_loaded(shell, cx);
}

fn wait_loaded(shell: &Entity<Shell>, cx: &mut VisualTestContext) {
    for _ in 0..200 {
        cx.run_until_parked();
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        let done = shell.read_with(cx, |s, cx| {
            s.journals
                .sheet()
                .is_some_and(|sh| !sh.read(cx).is_loading() && !sh.read(cx).is_busy())
        });
        if done {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("timed out waiting for journals sheet job");
}

fn wait_toast(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> (String, bool) {
    for _ in 0..200 {
        cx.run_until_parked();
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        let ready = shell.read_with(cx, |s, cx| {
            let idle = s.journals.sheet().is_some_and(|sh| !sh.read(cx).is_busy());
            let toast = s.model(cx).toast.clone();
            idle.then_some(toast).flatten()
        });
        if let Some(t) = ready {
            return (t.text, t.error);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("timed out waiting for trash toast");
}

fn click_selector(cx: &mut VisualTestContext, sel: &str) {
    let leak: &'static str = Box::leak(sel.to_string().into_boxed_str());
    let at = cx
        .debug_bounds(leak)
        .unwrap_or_else(|| panic!("{sel} is drawn"))
        .center();
    cx.simulate_click(at, Modifiers::default());
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
}

/// vitest: components/JournalsSheet.test.ts "JournalsSheet > lists journals newest first and tags interrupted and unreadable ones"
#[gpui::test]
fn lists_journals_newest_first_and_tags_interrupted_and_unreadable(cx: &mut TestAppContext) {
    let unreadable = journal("apply-9", 0, true, 512, false);
    let (backend, state) =
        FakeJournals::with_lists(vec![Ok(vec![recent(), old_interrupted(), unreadable])]);
    let (shell, cx) = mount(cx, backend);
    open_sheet(&shell, cx);

    assert_eq!(state.lock().unwrap().list_calls, 1);
    shell.read_with(cx, |s, cx| {
        let sh = s.journals.sheet().unwrap().read(cx);
        assert_eq!(sh.journals().len(), 3);
        assert_eq!(sh.journals()[0].name, recent().name);
        assert_eq!(format_size(old_interrupted().bytes), "3.0 MB");
        assert_eq!(format_when(recent().created_ms), format_when(NOW - 2 * DAY));
    });
    assert!(cx.debug_bounds("journal-row-0").is_some());
    assert!(cx.debug_bounds("journal-interrupted-1").is_some());
    assert!(cx.debug_bounds("journal-unreadable-2").is_some());
}

/// vitest: components/JournalsSheet.test.ts "JournalsSheet > shows the empty and error states"
#[gpui::test]
fn shows_empty_and_error_states(cx: &mut TestAppContext) {
    let (backend, _state) =
        FakeJournals::with_lists(vec![Ok(vec![]), Err("disk gone".to_string())]);
    let (shell, cx) = mount(cx, backend);
    open_sheet(&shell, cx);
    assert!(cx.debug_bounds("journals-empty").is_some());

    shell.update_in(cx, |s, _, cx| {
        s.journals.sheet().unwrap().update(cx, |sh, cx| sh.load(cx));
    });
    wait_loaded(&shell, cx);
    assert!(cx.debug_bounds("journals-error").is_some());
    shell.read_with(cx, |s, cx| {
        assert_eq!(
            s.journals.sheet().unwrap().read(cx).load_error(),
            Some("disk gone")
        );
    });
}

/// vitest: components/JournalsSheet.test.ts "JournalsSheet > selects only finished journals older than 30 days"
#[gpui::test]
fn selects_only_finished_journals_older_than_30_days(cx: &mut TestAppContext) {
    let (backend, _state) =
        FakeJournals::with_lists(vec![Ok(vec![recent(), old_done(), old_interrupted()])]);
    let (shell, cx) = mount(cx, backend);
    open_sheet(&shell, cx);

    click_selector(cx, "journals-select-old");
    shell.read_with(cx, |s, cx| {
        let sh = s.journals.sheet().unwrap().read(cx);
        assert_eq!(sh.selected(), &[old_done().name]);
        assert_eq!(sh.consequence_text(), "1 selected · 300.0 KB");
    });

    click_selector(cx, "journals-select-none");
    shell.read_with(cx, |s, cx| {
        assert!(s.journals.sheet().unwrap().read(cx).selected().is_empty());
    });
}

/// vitest: components/JournalsSheet.test.ts "JournalsSheet > disables Move to Trash without a selection and warns about interrupted writes"
#[gpui::test]
fn disables_move_to_trash_without_selection_and_warns_about_interrupted_writes(
    cx: &mut TestAppContext,
) {
    let (backend, _state) = FakeJournals::with_lists(vec![Ok(vec![recent(), old_interrupted()])]);
    let (shell, cx) = mount(cx, backend);
    open_sheet(&shell, cx);

    shell.read_with(cx, |s, cx| {
        let sh = s.journals.sheet().unwrap().read(cx);
        assert!(!sh.can_trash());
        assert!(!sh.has_interrupted_selected());
    });
    assert!(cx.debug_bounds("journals-interrupted-warning").is_none());

    click_selector(cx, "journal-row-1");
    shell.read_with(cx, |s, cx| {
        let sh = s.journals.sheet().unwrap().read(cx);
        assert!(sh.can_trash());
        assert!(sh.has_interrupted_selected());
    });
    assert!(cx.debug_bounds("journals-interrupted-warning").is_some());
    assert_eq!(
        INTERRUPTED_WARNING,
        "Includes an interrupted write. You may need it to restore the keyboard."
    );
}

/// vitest: components/JournalsSheet.test.ts "JournalsSheet > moves the selected journals to the Trash, reloads, and reports"
#[gpui::test]
fn moves_selected_journals_to_trash_reloads_and_reports(cx: &mut TestAppContext) {
    let (backend, state) =
        FakeJournals::with_lists(vec![Ok(vec![recent(), old_done()]), Ok(vec![recent()])]);
    state.lock().unwrap().trash_result = Some(Ok(1));
    let (shell, cx) = mount(cx, backend);
    open_sheet(&shell, cx);

    click_selector(cx, "journal-row-1");
    click_selector(cx, "journals-trash");
    let (text, error) = wait_toast(&shell, cx);
    assert_eq!(text, "Moved 1 journal to the Trash");
    assert!(!error);

    let s = state.lock().unwrap();
    assert_eq!(s.trashed, vec![vec![old_done().name]]);
    assert_eq!(s.list_calls, 2);
    drop(s);
    shell.read_with(cx, |s, cx| {
        assert_eq!(s.journals.sheet().unwrap().read(cx).journals().len(), 1);
    });
}

/// vitest: components/JournalsSheet.test.ts "JournalsSheet > reports a failed move as an error and reloads"
#[gpui::test]
fn reports_failed_move_as_error_and_reloads(cx: &mut TestAppContext) {
    let err = "could not move apply-2 to the Trash";
    let (backend, state) = FakeJournals::with_lists(vec![
        Ok(vec![recent(), old_done()]),
        Ok(vec![recent(), old_done()]),
    ]);
    state.lock().unwrap().trash_result = Some(Err(err.into()));
    let (shell, cx) = mount(cx, backend);
    open_sheet(&shell, cx);

    click_selector(cx, "journal-row-1");
    click_selector(cx, "journals-trash");
    let (text, is_error) = wait_toast(&shell, cx);
    assert_eq!(text, err);
    assert!(is_error);
    assert_eq!(state.lock().unwrap().list_calls, 2);
}
