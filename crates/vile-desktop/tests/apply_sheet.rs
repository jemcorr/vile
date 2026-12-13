//! Apply sheet view tests, ported from `app/src/components/ApplySheet.test.ts` against an
//! injectable [`ApplyBackend`] (never writes to real HID or real app data dir).

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::Duration;

use gpui::{
    Entity, Modifiers, ScrollDelta, ScrollEvent, ScrollSource, TestAppContext, TouchPhase,
    VisualTestContext, point, px, size,
};
use vile_app_core::app::{AppModel, Applying};
use vile_app_core::apply_view::{section_name, unlock_fraction};
use vile_app_core::settings::Settings;
use vile_apply::{
    ApplyError, Change, Counts, ErrorKind, FieldResult, Progress, Review, Section, SectionChanges,
    UnlockKey, UnlockNote, Verdict,
};
use vile_core::Document;
use vile_desktop::apply::Writes;
use vile_desktop::menus;
use vile_desktop::startup::{self, PLATFORM};
use vile_desktop::views::Shell;
use vile_desktop::views::apply_sheet::{ApplyBackend, ApplyPhase, ApplySheet};
use vile_desktop::views::unlock_hold::seconds_left;
use vile_device::DeviceDescriptor;
use vile_plan::{Outcome, Stop};
use vile_session::Session;
use vile_ui::jobs::Reporter;

struct PendingApprove {
    reporter: Mutex<Option<Reporter<Progress>>>,
    result: Mutex<Option<Result<Verdict, ApplyError>>>,
    entered: (Mutex<bool>, Condvar),
    done: (Mutex<bool>, Condvar),
}

impl PendingApprove {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            reporter: Mutex::new(None),
            result: Mutex::new(None),
            entered: (Mutex::new(false), Condvar::new()),
            done: (Mutex::new(false), Condvar::new()),
        })
    }

    fn wait_entered(&self) {
        let (lock, cv) = &self.entered;
        let mut guard = lock.lock().unwrap();
        while !*guard {
            guard = cv.wait(guard).unwrap();
        }
    }

    fn emit(&self, event: Progress) {
        let r = self.reporter.lock().unwrap();
        if let Some(rep) = r.as_ref() {
            rep.report(event);
        }
    }

    fn finish(&self, verdict: Result<Verdict, ApplyError>) {
        *self.result.lock().unwrap() = Some(verdict);
        let (lock, cv) = &self.done;
        let mut guard = lock.lock().unwrap();
        *guard = true;
        cv.notify_all();
    }
}

#[derive(Default)]
struct FakeState {
    reviews: VecDeque<Result<Review, ApplyError>>,
    approves: VecDeque<Result<Verdict, ApplyError>>,
    pending_approve: Option<Arc<PendingApprove>>,
    review_calls: Vec<(String, Option<Vec<Section>>)>,
    approve_calls: Vec<(String, Option<Vec<Section>>, String)>,
}

struct FakeApplyBackend(Arc<Mutex<FakeState>>);

impl FakeApplyBackend {
    fn new(
        reviews: Vec<Result<Review, ApplyError>>,
        approves: Vec<Result<Verdict, ApplyError>>,
    ) -> (Arc<Self>, Arc<Mutex<FakeState>>) {
        let state = Arc::new(Mutex::new(FakeState {
            reviews: reviews.into(),
            approves: approves.into(),
            pending_approve: None,
            review_calls: Vec::new(),
            approve_calls: Vec::new(),
        }));
        (Arc::new(Self(state.clone())), state)
    }

    fn with_pending(
        reviews: Vec<Result<Review, ApplyError>>,
    ) -> (Arc<Self>, Arc<Mutex<FakeState>>, Arc<PendingApprove>) {
        let pending = PendingApprove::new();
        let state = Arc::new(Mutex::new(FakeState {
            reviews: reviews.into(),
            approves: VecDeque::new(),
            pending_approve: Some(pending.clone()),
            review_calls: Vec::new(),
            approve_calls: Vec::new(),
        }));
        (Arc::new(Self(state.clone())), state, pending)
    }
}

impl ApplyBackend for FakeApplyBackend {
    fn review(
        &self,
        path: &str,
        _: Document,
        _: String,
        sections: Option<Vec<Section>>,
    ) -> Result<Review, ApplyError> {
        let mut s = self.0.lock().unwrap();
        s.review_calls.push((path.to_string(), sections));
        s.reviews
            .pop_front()
            .unwrap_or_else(|| Err(ApplyError::new(ErrorKind::Device, "missing mock review")))
    }

    fn approve(
        &self,
        path: &str,
        _: Document,
        _: String,
        sections: Option<Vec<Section>>,
        digest: String,
        _: PathBuf,
        progress: Reporter<Progress>,
    ) -> Result<Verdict, ApplyError> {
        let pending = {
            let mut s = self.0.lock().unwrap();
            s.approve_calls
                .push((path.to_string(), sections, digest.clone()));
            s.pending_approve.take()
        };
        if let Some(p) = pending {
            *p.reporter.lock().unwrap() = Some(progress);
            {
                let (lock, cv) = &p.entered;
                let mut g = lock.lock().unwrap();
                *g = true;
                cv.notify_all();
            }
            {
                let (lock, cv) = &p.done;
                let mut g = lock.lock().unwrap();
                while !*g {
                    g = cv.wait(g).unwrap();
                }
            }
            return p
                .result
                .lock()
                .unwrap()
                .take()
                .unwrap_or_else(|| Err(ApplyError::new(ErrorKind::Device, "aborted pending")));
        }
        let mut s = self.0.lock().unwrap();
        s.approves
            .pop_front()
            .unwrap_or_else(|| Err(ApplyError::new(ErrorKind::Device, "missing mock verdict")))
    }
}

fn counts() -> Counts {
    Counts {
        reads: 1200,
        writes: 3,
        unlocks: 0,
    }
}

fn digest() -> String {
    "ab".repeat(32)
}

fn device(path: &str) -> DeviceDescriptor {
    DeviceDescriptor {
        path: path.into(),
        vendor_id: 0x4653,
        product_id: 0x0004,
        product: Some("Corne v4".into()),
        serial: Some("vial:0".into()),
        uid: Some(0x501),
        vial_protocol: Some(6),
        error: None,
        requests: 1,
    }
}

fn sample_changes() -> Vec<Change> {
    vec![
        Change {
            field: "layer 0 r0c1".into(),
            section: Some(Section::Keymap),
            from: "KC_B".into(),
            to: "KC_L".into(),
            keycode: true,
            unlock: false,
        },
        Change {
            field: "combo 4".into(),
            section: Some(Section::Combos),
            from: "[] -> KC_NO".into(),
            to: "[KC_F21 + KC_F22] -> KC_F23".into(),
            keycode: false,
            unlock: false,
        },
        Change {
            field: "setting 19".into(),
            section: Some(Section::Settings),
            from: "80".into(),
            to: "81".into(),
            keycode: false,
            unlock: false,
        },
    ]
}

fn sample_review() -> Review {
    Review {
        device: device("sim:0"),
        summary: String::new(),
        changes: sample_changes(),
        sections: vec![
            SectionChanges {
                section: Section::Keymap,
                changes: 1,
            },
            SectionChanges {
                section: Section::Combos,
                changes: 1,
            },
            SectionChanges {
                section: Section::Settings,
                changes: 1,
            },
        ],
        noop: false,
        conflicts: 0,
        blocked: None,
        unlock: None,
        digest: digest(),
        counts: counts(),
    }
}

fn sample_verdict() -> Verdict {
    Verdict {
        fields: vec![FieldResult {
            field: "layer 0 r0c1".into(),
            state: "verified".into(),
        }],
        unplanned: Vec::new(),
        write: vec!["Write: verified by read-back and by a full read of the keyboard.".into()],
        outcome: Outcome::Finished,
        relocked: false,
        lock_error: None,
        synchronized: true,
        journal: PathBuf::from("/data/journals/apply-1"),
        counts: counts(),
    }
}

fn temp_journals_dir(tag: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("apply-sheet-j-{tag}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn install_sim_once() {
    static INIT: OnceLock<()> = OnceLock::new();
    INIT.get_or_init(|| {
        let layout =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/corne_v32.vil");
        let spec = format!("corne-owner={}", layout.display());
        vile_device::worker::install(Box::new(move || vile_apply::backend::sim(&spec)))
            .expect("simulator worker installs once");
    });
}

fn mount(
    cx: &mut TestAppContext,
    backend: Arc<dyn ApplyBackend>,
    journals_dir: PathBuf,
) -> (Entity<Shell>, &mut VisualTestContext) {
    install_sim_once();
    cx.executor().allow_parking();
    cx.update(|cx| {
        vile_ui::text_input::bind_keys(cx);
        let (light, dark) = vile_desktop::theme::themes();
        vile_ui::theme::init(cx, light, dark, vile_ui::theme::ThemeMode::Dark);
        startup::install_guards(cx);
        let b = menus::bindings(menus::current_platform(), |_| true, cx);
        cx.bind_keys(b);
        menus::install_handlers(cx);
    });
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/corne.vil");
    let (shell, vcx) = cx.add_window_view(move |window, cx| {
        let mut session = Session::new();
        session.open_path(&fixture).unwrap();
        let model = AppModel::with_session(session, PLATFORM, Settings::default());
        let mut shell = Shell::new(model, window, cx);
        shell.apply.backend = Some(backend);
        shell.apply.journals_dir = Some(journals_dir);
        shell
    });
    vcx.run_until_parked();
    vcx.update(|window, _| window.refresh());
    vcx.run_until_parked();
    (shell, vcx)
}

fn open_apply(shell: &Entity<Shell>, cx: &mut VisualTestContext) {
    shell.update_in(cx, |s, window, cx| {
        s.state.update(cx, |st, _| {
            st.model.sheets.applying = Some(Applying {
                path: "sim:0".into(),
                name: "Corne v4".into(),
            });
        });
        s.apply
            .sync(&s.overlays, &s.state, &s.board_focus, window, cx);
    });
    wait_settled(shell, cx);
}

fn sheet(shell: &Entity<Shell>, cx: &VisualTestContext) -> Entity<ApplySheet> {
    shell.read_with(cx, |s, _| {
        s.apply.sheet().cloned().expect("apply sheet open")
    })
}

fn wait_until(
    shell: &Entity<Shell>,
    cx: &mut VisualTestContext,
    mut pred: impl FnMut(&ApplySheet) -> bool,
) {
    for _ in 0..400 {
        cx.run_until_parked();
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        let matched = shell.read_with(cx, |s, cx| {
            s.apply.sheet().is_some_and(|sh| pred(sh.read(cx)))
        });
        if matched {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("timed out waiting for ApplySheet predicate");
}

fn wait_settled(shell: &Entity<Shell>, cx: &mut VisualTestContext) {
    wait_until(shell, cx, |sh| {
        !matches!(sh.phase(), ApplyPhase::Reviewing | ApplyPhase::Applying(_))
    });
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

/// vitest: components/ApplySheet.test.ts "ApplySheet > reviews every section, then writes the reviewed plan with its digest"
#[gpui::test]
fn reviews_every_section_then_writes_the_reviewed_plan_with_its_digest(cx: &mut TestAppContext) {
    let (backend, state) =
        FakeApplyBackend::new(vec![Ok(sample_review())], vec![Ok(sample_verdict())]);
    let (shell, cx) = mount(cx, backend, temp_journals_dir("review-write"));
    open_apply(&shell, cx);

    {
        let st = state.lock().unwrap();
        assert_eq!(st.review_calls, vec![("sim:0".to_string(), None)]);
    }
    let sh = sheet(&shell, cx);
    sh.read_with(cx, |sh, _| {
        assert!(sh.can_approve());
        let r = sh.review().unwrap();
        assert_eq!(r.changes[0].from, "KC_B");
        assert_eq!(r.changes[0].to, "KC_L");
    });

    click_selector(cx, "apply-approve");
    wait_settled(&shell, cx);

    {
        let st = state.lock().unwrap();
        assert_eq!(
            st.approve_calls,
            vec![("sim:0".to_string(), None, digest())]
        );
    }
    assert!(cx.debug_bounds("apply-synchronized").is_some());
    click_selector(cx, "apply-done-button");
    shell.read_with(cx, |s, cx| {
        assert!(s.model(cx).sheets.applying.is_none());
        assert!(s.apply.sheet().is_none());
    });
}

/// vitest: components/ApplySheet.test.ts "ApplySheet > reports the write as running until it ends"
#[gpui::test]
fn reports_the_write_as_running_until_it_ends(cx: &mut TestAppContext) {
    let (backend, _state, pending) = FakeApplyBackend::with_pending(vec![Ok(sample_review())]);
    let (shell, cx) = mount(cx, backend, temp_journals_dir("running-guard"));
    open_apply(&shell, cx);

    click_selector(cx, "apply-approve");
    pending.wait_entered();
    cx.run_until_parked();

    let sh = sheet(&shell, cx);
    sh.read_with(cx, |sh, cx| {
        assert!(sh.writing());
        assert!(cx.global::<Writes>().0.busy());
    });
    shell.read_with(cx, |s, cx| assert!(s.model(cx).writing()));

    pending.finish(Ok(sample_verdict()));
    wait_settled(&shell, cx);

    sh.read_with(cx, |sh, cx| {
        assert!(!sh.writing());
        assert!(!cx.global::<Writes>().0.busy());
    });
    shell.read_with(cx, |s, cx| assert!(!s.model(cx).writing()));
}

/// vitest: components/ApplySheet.test.ts "ApplySheet > reviews again with the ticked sections only"
#[gpui::test]
fn reviews_again_with_the_ticked_sections_only(cx: &mut TestAppContext) {
    let mut second = sample_review();
    second.changes = second.changes[1..].to_vec();
    let (backend, state) = FakeApplyBackend::new(
        vec![Ok(sample_review()), Ok(second)],
        vec![Ok(sample_verdict())],
    );
    let (shell, cx) = mount(cx, backend, temp_journals_dir("sections"));
    open_apply(&shell, cx);

    let sh = sheet(&shell, cx);
    sh.read_with(cx, |sh, _| {
        assert_eq!(
            sh.chosen(),
            &[Section::Keymap, Section::Combos, Section::Settings]
        );
    });

    // Untick Keymap (`apply-section-0`): re-reviews Combos + Settings.
    click_selector(cx, "apply-section-0");
    wait_settled(&shell, cx);

    {
        let st = state.lock().unwrap();
        assert_eq!(
            st.review_calls.last().unwrap(),
            &(
                "sim:0".to_string(),
                Some(vec![Section::Combos, Section::Settings])
            )
        );
    }
    sh.read_with(cx, |sh, _| {
        assert!(sh.can_approve());
        assert_eq!(sh.review().unwrap().changes.len(), 2);
    });

    click_selector(cx, "apply-approve");
    wait_settled(&shell, cx);

    let st = state.lock().unwrap();
    assert_eq!(
        st.approve_calls,
        vec![(
            "sim:0".to_string(),
            Some(vec![Section::Combos, Section::Settings]),
            digest(),
        )]
    );
}

/// vitest: components/ApplySheet.test.ts "ApplySheet > offers encoders, layout options and macros ticked, with the macro unlock"
#[gpui::test]
fn offers_encoders_layout_options_and_macros_ticked_with_the_macro_unlock(cx: &mut TestAppContext) {
    let ch = |field: &str, section: Section, unlock: bool| Change {
        field: field.into(),
        section: Some(section),
        from: "a".into(),
        to: "b".into(),
        keycode: false,
        unlock,
    };
    let mut rev = sample_review();
    rev.changes = vec![
        ch("encoder 1 0 cw", Section::Encoders, false),
        ch("layout options", Section::LayoutOptions, false),
        ch("macros", Section::Macros, true),
    ];
    rev.sections = vec![
        SectionChanges {
            section: Section::Encoders,
            changes: 1,
        },
        SectionChanges {
            section: Section::LayoutOptions,
            changes: 1,
        },
        SectionChanges {
            section: Section::Macros,
            changes: 1,
        },
    ];
    rev.unlock = Some(UnlockNote {
        steps: vec!["macros".into()],
        keys: Vec::new(),
        keys_text: "r0c0 and r0c1".into(),
        seconds: 8.0,
        timeout_s: 30,
    });
    let (backend, _state) = FakeApplyBackend::new(vec![Ok(rev)], Vec::new());
    let (shell, cx) = mount(cx, backend, temp_journals_dir("encoders-macros"));
    open_apply(&shell, cx);

    let sh = sheet(&shell, cx);
    sh.read_with(cx, |sh, _| {
        assert_eq!(
            sh.offered()
                .iter()
                .map(|s| format!("{} · {}", section_name(s.section), s.changes))
                .collect::<Vec<_>>(),
            vec!["Encoders · 1", "Layout options · 1", "Macros · 1"]
        );
        assert_eq!(
            sh.chosen(),
            &[Section::Encoders, Section::LayoutOptions, Section::Macros]
        );
        let u = sh.review().unwrap().unlock.as_ref().unwrap();
        assert_eq!(u.steps, vec!["macros"]);
    });
    assert!(cx.debug_bounds("apply-unlock-callout").is_some());
}

/// vitest: components/ApplySheet.test.ts "ApplySheet > prompts for the unlock keys and counts the polls down"
#[gpui::test]
fn prompts_for_the_unlock_keys_and_counts_the_polls_down(cx: &mut TestAppContext) {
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
    let mut rev = sample_review();
    rev.changes = vec![Change {
        field: "layer 6 r0c0".into(),
        section: Some(Section::Keymap),
        from: "KC_TRNS".into(),
        to: "QK_BOOT".into(),
        keycode: true,
        unlock: true,
    }];
    rev.sections = vec![SectionChanges {
        section: Section::Keymap,
        changes: 1,
    }];
    rev.unlock = Some(UnlockNote {
        steps: vec!["layer 6 r0c0".into()],
        keys: keys.clone(),
        keys_text: "r0c0 (KC_NO on layer 0) and r0c1 (KC_B on layer 0)".into(),
        seconds: 8.0,
        timeout_s: 30,
    });
    let (backend, _state, pending) = FakeApplyBackend::with_pending(vec![Ok(rev)]);
    let (shell, cx) = mount(cx, backend, temp_journals_dir("unlock-polls"));
    open_apply(&shell, cx);
    assert!(cx.debug_bounds("apply-unlock-callout").is_some());

    click_selector(cx, "apply-approve");
    pending.wait_entered();

    pending.emit(Progress::Journal {
        dir: PathBuf::from("/data/journals/apply-2"),
    });
    pending.emit(Progress::Hold {
        keys,
        text: "r0c0 (KC_NO on layer 0) and r0c1 (KC_B on layer 0)".into(),
        timeout_s: 30,
    });
    wait_until(&shell, cx, |sh| sh.run().is_some_and(|r| r.hold.is_some()));

    assert!(cx.debug_bounds("unlock-hold-block").is_some());
    assert!(cx.debug_bounds("unlock-status").is_some());
    let sh = sheet(&shell, cx);
    sh.read_with(cx, |sh, _| {
        let run = sh.run().unwrap();
        assert_eq!(seconds_left(run), 30);
    });

    pending.emit(Progress::Poll {
        counter: 50,
        max: 50,
    });
    pending.emit(Progress::Poll {
        counter: 49,
        max: 50,
    });
    pending.emit(Progress::Poll {
        counter: 50,
        max: 50,
    });
    wait_until(&shell, cx, |sh| sh.run().is_some_and(|r| r.released));
    assert!(cx.debug_bounds("unlock-released").is_some());

    pending.emit(Progress::Poll {
        counter: 20,
        max: 50,
    });
    wait_until(&shell, cx, |sh| {
        sh.run().is_some_and(|r| !r.released && r.counter == 20)
    });
    assert!(cx.debug_bounds("unlock-released").is_none());
    sh.read_with(cx, |sh, _| {
        let frac = unlock_fraction(sh.run().unwrap());
        assert!((frac - 0.6).abs() < 1e-6);
    });

    // Escape cannot stop a write in progress.
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    shell.read_with(cx, |s, cx| {
        assert!(s.model(cx).sheets.applying.is_some());
        assert!(s.apply.sheet().is_some());
    });

    pending.emit(Progress::Unlocked);
    pending.emit(Progress::Verified {
        index: 0,
        total: 1,
        field: "layer 6 r0c0".into(),
    });
    pending.emit(Progress::Locked { error: None });
    pending.emit(Progress::Reading);
    wait_until(&shell, cx, |sh| {
        sh.run().is_some_and(|r| {
            r.unlocked && r.verified.len() == 1 && r.locked == Some(None) && r.reading
        })
    });

    let mut v = sample_verdict();
    v.relocked = true;
    pending.finish(Ok(v));
    wait_settled(&shell, cx);
    assert!(cx.debug_bounds("apply-synchronized").is_some());
}

/// vitest: components/ApplySheet.test.ts "ApplySheet > blocks a plan the writer refuses and a plan with nothing to write"
#[gpui::test]
fn blocks_a_plan_the_writer_refuses_and_a_plan_with_nothing_to_write(cx: &mut TestAppContext) {
    let mut blocked = sample_review();
    blocked.blocked = Some(ApplyError::new(
        ErrorKind::Refused,
        "this plan cannot be written: needs unlock",
    ));
    let mut noop = sample_review();
    noop.noop = true;
    noop.changes.clear();
    noop.sections.clear();

    let (backend, _state) = FakeApplyBackend::new(vec![Ok(blocked), Ok(noop)], Vec::new());
    let (shell, cx) = mount(cx, backend, temp_journals_dir("refused-noop"));
    open_apply(&shell, cx);

    let sh = sheet(&shell, cx);
    sh.read_with(cx, |sh, _| {
        assert!(!sh.can_approve());
        let b = sh.review().unwrap().blocked.as_ref().unwrap();
        assert_eq!(b.kind, ErrorKind::Refused);
        assert_eq!(b.message, "this plan cannot be written: needs unlock");
    });
    assert!(cx.debug_bounds("apply-blocked").is_some());

    sh.update(cx, |sh, cx| sh.load(None, cx));
    wait_settled(&shell, cx);
    sh.read_with(cx, |sh, _| assert!(!sh.can_approve()));
    assert!(cx.debug_bounds("apply-noop").is_some());
}

/// Refusal outcomes show the right recovery action button (`ApplyPickOther` or `ApplyRetry`).
#[gpui::test]
fn shows_refusal_recovery_actions_for_exclusive_unlocked_and_other_keyboard(
    cx: &mut TestAppContext,
) {
    let err = |kind: ErrorKind| ApplyError::new(kind, format!("cli message for {kind:?}"));
    let (backend, _state) = FakeApplyBackend::new(
        vec![
            Err(err(ErrorKind::ExclusiveAccess)),
            Err(err(ErrorKind::Unlocked)),
            Err(err(ErrorKind::OtherKeyboard)),
        ],
        Vec::new(),
    );
    let (shell, cx) = mount(cx, backend, temp_journals_dir("refusal-actions"));
    open_apply(&shell, cx);

    // ExclusiveAccess shows Review again.
    let sh = sheet(&shell, cx);
    sh.read_with(cx, |sh, _| {
        assert_eq!(sh.error().unwrap().kind, ErrorKind::ExclusiveAccess);
    });
    assert!(cx.debug_bounds("apply-retry").is_some());

    // Unlocked shows Review again.
    sh.update(cx, |sh, cx| sh.load(None, cx));
    wait_settled(&shell, cx);
    sh.read_with(cx, |sh, _| {
        assert_eq!(sh.error().unwrap().kind, ErrorKind::Unlocked);
    });
    assert!(cx.debug_bounds("apply-retry").is_some());

    // OtherKeyboard shows Choose keyboard and opens the keyboard picker on click.
    sh.update(cx, |sh, cx| sh.load(None, cx));
    wait_settled(&shell, cx);
    sh.read_with(cx, |sh, _| {
        assert_eq!(sh.error().unwrap().kind, ErrorKind::OtherKeyboard);
    });
    assert!(cx.debug_bounds("apply-pick-other").is_some());

    click_selector(cx, "apply-pick-other");
    shell.read_with(cx, |s, cx| {
        assert!(s.model(cx).sheets.applying.is_none());
        assert!(s.model(cx).sheets.picker.is_some());
    });
}

/// vitest: components/ApplySheet.test.ts "ApplySheet > asks for a replug after a timed-out unlock"
#[gpui::test]
fn asks_for_a_replug_after_a_timed_out_unlock(cx: &mut TestAppContext) {
    let err = ApplyError {
        kind: ErrorKind::UnlockTimedOut,
        message: "the unlock did not complete: the keyboard did not unlock within 30 s; ...; replug it. Nothing was written".into(),
        counts: Some(Counts {
            reads: 1230,
            writes: 0,
            unlocks: 201,
        }),
        journal: Some(PathBuf::from("/data/journals/apply-3")),
    };
    let (backend, _state) = FakeApplyBackend::new(vec![Ok(sample_review())], vec![Err(err)]);
    let (shell, cx) = mount(cx, backend, temp_journals_dir("unlock-timeout"));
    open_apply(&shell, cx);

    click_selector(cx, "apply-approve");
    wait_settled(&shell, cx);

    let sh = sheet(&shell, cx);
    sh.read_with(cx, |sh, _| {
        let e = sh.error().unwrap();
        assert_eq!(e.kind, ErrorKind::UnlockTimedOut);
        assert_eq!(e.counts.unwrap().unlocks, 201);
        assert_eq!(
            e.journal.as_deref(),
            Some(std::path::Path::new("/data/journals/apply-3"))
        );
    });
    assert!(cx.debug_bounds("apply-failed").is_some());
    assert!(cx.debug_bounds("apply-retry").is_some());
}

/// vitest: components/ApplySheet.test.ts "ApplySheet > reports a stopped write that needs reconciling"
#[gpui::test]
fn reports_a_stopped_write_that_needs_reconciling(cx: &mut TestAppContext) {
    let mut v = sample_verdict();
    v.synchronized = false;
    v.outcome = Outcome::Stopped {
        step: 0,
        stop: Stop::EchoWithoutWrite,
    };
    v.fields = vec![FieldResult {
        field: "layer 0 r0c1".into(),
        state: "unchanged".into(),
    }];
    v.write = vec!["Write: stopped at step 1: EchoWithoutWrite".into()];

    let (backend, _state) = FakeApplyBackend::new(vec![Ok(sample_review())], vec![Ok(v)]);
    let (shell, cx) = mount(cx, backend, temp_journals_dir("stopped-reconcile"));
    open_apply(&shell, cx);

    click_selector(cx, "apply-approve");
    wait_settled(&shell, cx);

    assert!(cx.debug_bounds("apply-outcome-failure").is_some());
    assert!(cx.debug_bounds("apply-synchronized").is_none());
    let sh = sheet(&shell, cx);
    sh.read_with(cx, |sh, _| {
        let outcome = vile_app_core::apply_view::verdict_outcome(sh.verdict().unwrap()).unwrap();
        assert_eq!(outcome.kind, ErrorKind::NotSynchronized);
        assert!(outcome.message.contains("not synchronized; do not retry"));
        assert!(sh.verdict().unwrap().write[0].contains("EchoWithoutWrite"));
    });

    click_selector(cx, "apply-done-button");
    shell.read_with(cx, |s, cx| {
        assert!(s.model(cx).sheets.applying.is_none());
    });
}

/// vitest: components/ApplySheet.test.ts "ApplySheet > reports a failed relock before the sync state"
#[gpui::test]
fn reports_a_failed_relock_before_the_sync_state(cx: &mut TestAppContext) {
    let mut v = sample_verdict();
    v.relocked = true;
    v.lock_error = Some("replug it".into());

    let (backend, _state) = FakeApplyBackend::new(vec![Ok(sample_review())], vec![Ok(v)]);
    let (shell, cx) = mount(cx, backend, temp_journals_dir("failed-relock"));
    open_apply(&shell, cx);

    click_selector(cx, "apply-approve");
    wait_settled(&shell, cx);

    assert!(cx.debug_bounds("apply-outcome-failure").is_some());
    assert!(cx.debug_bounds("apply-synchronized").is_none());
    sheet(&shell, cx).read_with(cx, |sh, _| {
        let outcome = vile_app_core::apply_view::verdict_outcome(sh.verdict().unwrap()).unwrap();
        assert_eq!(outcome.kind, ErrorKind::LockFailed);
        assert!(outcome.message.contains("replug it"));
    });
}

/// Verifies long device paths wrap/elide inside the window even in compact 820×700 viewports.
#[gpui::test]
fn long_path_does_not_overflow_narrow_window(cx: &mut TestAppContext) {
    let mut rev = sample_review();
    rev.device.path = format!("IOService:/{}", "very-long-usb-hid-segment/".repeat(10));
    let (backend, _state) = FakeApplyBackend::new(vec![Ok(rev)], Vec::new());
    let (shell, cx) = mount(cx, backend, temp_journals_dir("long-path"));
    cx.simulate_resize(size(px(820.), px(700.)));
    open_apply(&shell, cx);

    let panel = cx.debug_bounds("overlay-panel").expect("overlay panel");
    assert!(
        panel.right() <= px(820.) && panel.left() >= px(0.),
        "apply sheet overflowed narrow viewport: {panel:?}"
    );
}

#[gpui::test]
fn long_review_scrolls_to_the_controls_in_a_short_window(cx: &mut TestAppContext) {
    let mut rev = sample_review();
    rev.changes.extend((0..24).map(|i| Change {
        field: format!("encoder {i} 0 cw"),
        section: Some(Section::Encoders),
        from: "a".into(),
        to: "b".into(),
        keycode: false,
        unlock: false,
    }));
    rev.sections.push(SectionChanges {
        section: Section::Encoders,
        changes: 24,
    });
    let (backend, state) = FakeApplyBackend::new(vec![Ok(rev)], Vec::new());
    let (shell, cx) = mount(cx, backend, temp_journals_dir("scroll-controls"));
    cx.simulate_resize(size(px(640.), px(540.)));
    open_apply(&shell, cx);

    let panel = cx.debug_bounds("overlay-panel").expect("overlay panel");
    let viewport = cx.debug_bounds("overlay-scroll").expect("scroll viewport");
    let approve = cx.debug_bounds("apply-approve").expect("approve");
    assert_eq!(panel.size.width, px(616.));
    assert!((panel.size.height - px(540. * 0.86)).abs() <= px(1.));
    assert!(approve.top() > viewport.bottom());

    cx.simulate_event(ScrollEvent {
        position: viewport.center(),
        delta: ScrollDelta::Pixels(point(px(0.), px(-2000.))),
        modifiers: Modifiers::default(),
        touch_phase: TouchPhase::Moved,
        source: ScrollSource::Pointer,
    });
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    for selector in ["apply-cancel", "apply-approve"] {
        let control = cx.debug_bounds(selector).expect(selector);
        assert!(control.top() >= viewport.top() && control.bottom() <= viewport.bottom());
    }
    click_selector(cx, "apply-cancel");
    assert!(shell.read_with(cx, |s, _| s.apply.sheet().is_none()));
    assert!(state.lock().unwrap().approve_calls.is_empty());
}
