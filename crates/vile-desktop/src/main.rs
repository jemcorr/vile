//! GPUI test drive: open a .vil through vile-session, draw one layer, select
//! keys, edit them, undo/redo, and show the pending diff. No webview, no JS.
//!
//! Ideas taken from Zed: typed actions + context-scoped key bindings instead of
//! matching raw keys, a theme struct, and a native menu bar driven by the same
//! actions. Shortcuts mirror vile's `app/src/lib/shortcuts.ts`.

mod apply;
mod menus;
mod theme;

use std::path::PathBuf;
use std::time::Instant;

use apply::{ApplySheet, Closed, Notice, Writes, quit_or_restart_allowed};
use gpui::{
    App, Bounds, Context, Entity, FocusHandle, Focusable, Hsla, KeyBinding, Role, SharedString,
    Subscription, Window, WindowBounds, WindowOptions, actions, div, prelude::*, px, rgb, size,
};
use gpui_platform::application;
use vile_app_core::registry::CommandId;
use vile_session::{OpDto, SearchHitDto, Session, ViewModel};
use vile_ui::actions::ModalGuardExt;
use vile_ui::text_input::{self, TextInput};

actions!(
    vile,
    [
        Undo,
        Redo,
        ClearKeys,
        EditKey,
        FindKeycode,
        PrevLayer,
        NextLayer,
        Close,
        Confirm,
        HitNext,
        HitPrev,
        Quit,
        Restart,
        WriteToKeyboard,
        Approve
    ]
);

#[derive(Clone, PartialEq, gpui::Action)]
#[action(namespace = vile, no_json)]
struct SelectLayer(usize);

/// Colours in one place, as Zed's `theme` crate does (much smaller).
struct Theme {
    bg: Hsla,
    panel: Hsla,
    key: Hsla,
    key_hover: Hsla,
    key_changed: Hsla,
    key_selected: Hsla,
    border: Hsla,
    accent: Hsla,
    text: Hsla,
    muted: Hsla,
    error: Hsla,
}

impl Theme {
    fn dark() -> Self {
        Self {
            bg: rgb(0x1e1e2e).into(),
            panel: rgb(0x181825).into(),
            key: rgb(0x2a2b3c).into(),
            key_hover: rgb(0x34364a).into(),
            key_changed: rgb(0x3b3424).into(),
            key_selected: rgb(0x2a3a5a).into(),
            border: rgb(0x45475a).into(),
            accent: rgb(0x89b4fa).into(),
            text: rgb(0xcdd6f4).into(),
            muted: rgb(0x6c7086).into(),
            error: rgb(0xf38ba8).into(),
        }
    }
}

const UNIT: f32 = 54.0; // px per 1u key
const GAP: f32 = 3.0;

struct Spike {
    session: Session,
    view: ViewModel,
    theme: Theme,
    layer: usize,
    selected: Vec<String>,
    search: Entity<TextInput>,
    searching: bool,
    hits: Vec<SearchHitDto>,
    hit: usize,
    status: String,
    board_focus: FocusHandle,
    _search_changed: Subscription,
    _search_submitted: Subscription,
    rendered: bool,
    sheet: Option<(Entity<ApplySheet>, Subscription)>,
}

impl Spike {
    fn new(session: Session, view: ViewModel, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| TextInput::new("Find a keycode", cx));
        let _search_changed = cx.observe(&search, |this, search, cx| {
            let query = search.read(cx).text().to_owned();
            this.hits = if query.is_empty() {
                Vec::new()
            } else {
                this.session.search_keycodes(&query, 8)
            };
            this.hit = 0;
            cx.notify();
        });
        let _search_submitted = cx.subscribe_in(&search, window, |this, _, event, window, cx| {
            if matches!(event, text_input::TextInputEvent::Submitted(_)) {
                this.confirm(&Confirm, window, cx);
            }
        });
        let board_focus = cx.focus_handle();
        window.focus(&board_focus, cx);
        guard_window(window, cx);
        Self {
            session,
            view,
            theme: Theme::dark(),
            layer: 0,
            selected: Vec::new(),
            search,
            searching: false,
            hits: Vec::new(),
            hit: 0,
            status: String::new(),
            board_focus,
            _search_changed,
            _search_submitted,
            rendered: false,
            sheet: None,
        }
    }

    fn write_to_keyboard(
        &mut self,
        _: &WriteToKeyboard,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.sheet.is_some() {
            return;
        }
        let doc = match self.session.document() {
            Ok(doc) => doc.clone(),
            Err(e) => {
                self.status = e;
                cx.notify();
                return;
            }
        };
        let label = self
            .view
            .path
            .as_deref()
            .and_then(|p| std::path::Path::new(p).file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "the open layout".into());
        let sheet = cx.new(|cx| ApplySheet::new(doc, label, cx));
        let sub = cx.subscribe_in(&sheet, window, |this, _, _: &Closed, window, cx| {
            this.sheet = None;
            window.focus(&this.board_focus, cx);
            cx.notify();
        });
        let focus = sheet.focus_handle(cx);
        window.focus(&focus, cx);
        self.sheet = Some((sheet, sub));
        cx.notify();
    }

    fn apply(&mut self, op: OpDto, cx: &mut Context<Self>) {
        match self.session.apply_op(op) {
            Ok(view) => {
                self.view = view;
                self.status.clear();
            }
            Err(e) => self.status = e,
        }
        cx.notify();
    }

    fn undo(&mut self, _: &Undo, _: &mut Window, cx: &mut Context<Self>) {
        match self.session.undo() {
            Ok(view) => self.view = view,
            Err(e) => self.status = e,
        }
        cx.notify();
    }

    fn redo(&mut self, _: &Redo, _: &mut Window, cx: &mut Context<Self>) {
        match self.session.redo() {
            Ok(view) => self.view = view,
            Err(e) => self.status = e,
        }
        cx.notify();
    }

    fn clear_keys(&mut self, _: &ClearKeys, _: &mut Window, cx: &mut Context<Self>) {
        if !self.selected.is_empty() {
            let op = OpDto::ClearKeys {
                layer: self.layer,
                keys: self.selected.clone(),
            };
            self.apply(op, cx);
        }
    }

    fn open_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.searching = true;
        let focus = self.search.focus_handle(cx);
        window.focus(&focus, cx);
        cx.notify();
    }

    fn edit_key(&mut self, _: &EditKey, window: &mut Window, cx: &mut Context<Self>) {
        if !self.selected.is_empty() {
            self.open_search(window, cx);
        }
    }

    fn find_keycode(&mut self, _: &FindKeycode, window: &mut Window, cx: &mut Context<Self>) {
        if self.searching {
            self.close_search(window, cx); // repeating ⌘F closes what it opened
        } else {
            self.open_search(window, cx);
        }
    }

    fn close_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.searching = false;
        self.search.update(cx, |input, cx| input.reset(window, cx));
        window.focus(&self.board_focus, cx);
        cx.notify();
    }

    /// The one handler of registry commands from shortcuts and menu items. The spike runs only
    /// the commands in `spike_supports`; the others are ignored.
    fn run_command(&mut self, a: &menus::RunCommand, window: &mut Window, cx: &mut Context<Self>) {
        match a.id {
            CommandId::Undo => self.undo(&Undo, window, cx),
            CommandId::Redo => self.redo(&Redo, window, cx),
            CommandId::FindKeycode => self.find_keycode(&FindKeycode, window, cx),
            CommandId::ClearKeys => self.clear_keys(&ClearKeys, window, cx),
            CommandId::EditKey => self.edit_key(&EditKey, window, cx),
            CommandId::WriteKeyboard => self.write_to_keyboard(&WriteToKeyboard, window, cx),
            _ => {}
        }
    }

    fn close(&mut self, _: &Close, window: &mut Window, cx: &mut Context<Self>) {
        if self.searching {
            self.close_search(window, cx);
        } else {
            self.selected.clear();
            cx.notify();
        }
    }

    fn confirm(&mut self, _: &Confirm, window: &mut Window, cx: &mut Context<Self>) {
        let Some(hit) = self.hits.get(self.hit) else {
            return;
        };
        if self.selected.is_empty() {
            self.status = "Select keys first".into();
            cx.notify();
            return;
        }
        let op = OpDto::SetKeys {
            layer: self.layer,
            keys: self.selected.clone(),
            keycode: hit.insert.clone(),
        };
        self.apply(op, cx);
        self.close_search(window, cx);
    }

    fn hit_next(&mut self, _: &HitNext, _: &mut Window, cx: &mut Context<Self>) {
        if !self.hits.is_empty() {
            self.hit = (self.hit + 1) % self.hits.len();
            cx.notify();
        }
    }

    fn hit_prev(&mut self, _: &HitPrev, _: &mut Window, cx: &mut Context<Self>) {
        if !self.hits.is_empty() {
            self.hit = (self.hit + self.hits.len() - 1) % self.hits.len();
            cx.notify();
        }
    }

    fn set_layer(&mut self, layer: usize, cx: &mut Context<Self>) {
        if layer < self.view.layer_count {
            self.layer = layer;
            cx.notify();
        }
    }

    fn board(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = &self.theme;
        let Some(board) = &self.view.board else {
            return div().child("no board");
        };
        let cells = &self.view.layers[self.layer];
        let (mut max_x, mut max_y) = (0f32, 0f32);
        let mut keys = Vec::new();
        for key in &board.keys {
            // GPUI divs have no transform: rotated keys sit at their rotated
            // centre, drawn upright.
            let (cx_u, cy_u) = rotated_centre(key.x, key.y, key.w, key.h, key.r, key.rx, key.ry);
            let w = key.w as f32 * UNIT - GAP;
            let h = key.h as f32 * UNIT - GAP;
            let left = cx_u * UNIT - w / 2.0;
            let top = cy_u * UNIT - h / 2.0;
            max_x = max_x.max(left + w);
            max_y = max_y.max(top + h);
            let cell = cells.iter().find(|c| c.id == key.id);
            let label: SharedString = cell.map(|c| c.label.clone()).unwrap_or_default().into();
            let tip: SharedString = cell
                .map(|c| format!("{} — {}", c.wire, c.description))
                .unwrap_or_default()
                .into();
            let changed = cell.is_some_and(|c| c.changed);
            let selected = self.selected.contains(&key.id);
            let id = key.id.clone();
            let (hover, border) = (t.key_hover, if selected { t.accent } else { t.border });
            keys.push(
                div()
                    .id(SharedString::from(format!("key-{}", key.id)))
                    .role(Role::Button)
                    .aria_label(SharedString::from(format!("{} {}", key.id, tip)))
                    .absolute()
                    .left(px(left))
                    .top(px(top))
                    .w(px(w))
                    .h(px(h))
                    .rounded_md()
                    .border_1()
                    .border_color(border)
                    .bg(if selected {
                        t.key_selected
                    } else if changed {
                        t.key_changed
                    } else {
                        t.key
                    })
                    .hover(move |s| s.bg(hover))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xs()
                    .overflow_hidden()
                    .child(label)
                    .tooltip(move |_, cx| cx.new(|_| Tip(tip.clone())).into())
                    .on_click(cx.listener(move |this, e: &gpui::ClickEvent, window, cx| {
                        if e.modifiers().platform {
                            match this.selected.iter().position(|s| *s == id) {
                                Some(i) => {
                                    this.selected.remove(i);
                                }
                                None => this.selected.push(id.clone()),
                            }
                        } else {
                            this.selected = vec![id.clone()];
                        }
                        if !this.searching {
                            window.focus(&this.board_focus, cx);
                        }
                        cx.notify();
                    })),
            );
        }
        div().relative().w(px(max_x)).h(px(max_y)).children(keys)
    }

    fn search_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = &self.theme;
        let hits = self.hits.iter().enumerate().map(|(i, h)| {
            let active = i == self.hit;
            div()
                .id(("hit", i))
                .role(Role::ListBoxOption)
                .aria_label(SharedString::from(format!(
                    "{} {}",
                    h.insert, h.description
                )))
                .px_2()
                .py_1()
                .rounded_sm()
                .cursor_pointer()
                .when(active, |d| d.bg(t.key_selected))
                .flex()
                .gap_2()
                .child(
                    div()
                        .w(px(150.))
                        .text_color(t.accent)
                        .child(h.insert.clone()),
                )
                .child(
                    div()
                        .flex_1()
                        .text_color(t.muted)
                        .truncate()
                        .child(h.description.clone()),
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.hit = i;
                    this.confirm(&Confirm, window, cx);
                }))
        });
        div()
            .key_context("Search")
            .on_action(cx.listener(Self::confirm))
            .on_action(cx.listener(Self::hit_next))
            .on_action(cx.listener(Self::hit_prev))
            .w(px(640.))
            .flex()
            .flex_col()
            .gap_1()
            .p_2()
            .rounded_md()
            .bg(t.panel)
            .border_1()
            .border_color(t.border)
            .child(self.search.clone())
            .children(hits)
    }
}

fn rotated_centre(x: f64, y: f64, w: f64, h: f64, r: f64, rx: f64, ry: f64) -> (f32, f32) {
    let (cx, cy) = (x + w / 2.0, y + h / 2.0);
    if r == 0.0 {
        return (cx as f32, cy as f32);
    }
    let (s, c) = r.to_radians().sin_cos();
    let (dx, dy) = (cx - rx, cy - ry);
    ((rx + dx * c - dy * s) as f32, (ry + dx * s + dy * c) as f32)
}

struct Tip(SharedString);
impl Render for Tip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px_2()
            .py_1()
            .rounded_md()
            .bg(rgb(0x11111b))
            .border_1()
            .border_color(rgb(0x45475a))
            .text_xs()
            .text_color(rgb(0xcdd6f4))
            .child(self.0.clone())
    }
}

impl Render for Spike {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.rendered {
            self.rendered = true;
            trace("first_render");
            window.on_next_frame(|_, _| trace("next_frame"));
        }
        let t = &self.theme;
        let layers: Vec<_> = (0..self.view.layer_count)
            .map(|i| {
                let active = i == self.layer;
                div()
                    .id(("layer", i))
                    .role(Role::Tab)
                    .aria_label(SharedString::from(format!("Layer {i}")))
                    .px_3()
                    .py_1()
                    .rounded_md()
                    .cursor_pointer()
                    .bg(if active { t.accent } else { t.key })
                    .text_color(if active { t.bg } else { t.text })
                    .child(format!("{i}"))
                    .on_click(cx.listener(move |this, _, _, cx| this.set_layer(i, cx)))
            })
            .collect();
        let title = format!(
            "{}{}  ·  geometry: {}  ·  {} pending change(s)",
            self.view.path.as_deref().unwrap_or("untitled"),
            if self.view.dirty { " •" } else { "" },
            self.view.geometry_source,
            self.view.pending_diff.len(),
        );
        let diff = div()
            .id("diff")
            .flex()
            .flex_col()
            .gap_0p5()
            .max_h(px(160.))
            .overflow_y_scroll()
            .text_xs()
            .font_family("Menlo")
            .text_color(t.muted)
            .children(
                self.view
                    .pending_diff
                    .iter()
                    .map(|d| div().child(format!("[{}] {}", d.section, d.line))),
            );
        let board = div()
            .id("board")
            .key_context("Board")
            .track_focus(&self.board_focus)
            .on_action(cx.listener(Self::clear_keys))
            .on_action(cx.listener(Self::edit_key))
            .on_action(cx.listener(|this, _: &PrevLayer, _, cx| {
                this.set_layer(this.layer.saturating_sub(1), cx)
            }))
            .on_action(cx.listener(|this, _: &NextLayer, _, cx| this.set_layer(this.layer + 1, cx)))
            .on_action(cx.listener(|this, a: &SelectLayer, _, cx| this.set_layer(a.0, cx)))
            .child(self.board(cx));
        let this = cx.entity();
        div()
            .id("root")
            // A menu click or shortcut must not change the document behind the apply sheet.
            .modal_guard::<menus::RunCommand>(
                move |cx| this.read(cx).sheet.is_some(),
                menus::modal_allows,
            )
            .on_action(cx.listener(Self::run_command))
            .on_action(cx.listener(Self::close))
            .on_action(cx.listener(Self::write_to_keyboard))
            .size_full()
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .bg(t.bg)
            .text_color(t.text)
            .text_sm()
            .child(title)
            .child(div().flex().gap_2().children(layers))
            .child(board)
            .when(self.searching, |d| d.child(self.search_panel(cx)))
            .when(!self.status.is_empty(), |d| {
                d.child(div().text_color(t.error).child(self.status.clone()))
            })
            .when_some(
                cx.try_global::<Notice>().and_then(|n| n.0.clone()),
                |d, notice| d.child(div().text_color(t.error).child(notice)),
            )
            .child(diff)
            .when_some(self.sheet.as_ref().map(|(s, _)| s.clone()), |d, sheet| {
                d.child(
                    div()
                        .absolute()
                        .inset_0()
                        .bg(gpui::hsla(0., 0., 0., 0.5))
                        .flex()
                        .justify_center()
                        .items_start()
                        .pt(px(60.))
                        .child(sheet),
                )
            })
            .child(div().text_xs().text_color(t.muted).child(
                "click/⌘-click select · 0–9 or ←/→ layer · Enter type keycode · ⌘F find · ⌫ clear · Esc close · ⌘Z / ⇧⌘Z",
            ))
    }
}

/// Startup trace for the launch benchmark: appends "<label> <epoch ms>" to the
/// file named by the second CLI argument, when given.
fn trace(label: &str) {
    use std::io::Write;
    let Some(path) = std::env::args_os().nth(2) else {
        return;
    };
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs_f64() * 1000.0)
        .unwrap_or(0.0);
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = writeln!(f, "{label} {ms:.1}");
    }
}

/// The registry commands the spike handles in `Spike::run_command`.
fn spike_supports(id: CommandId) -> bool {
    matches!(
        id,
        CommandId::Undo
            | CommandId::Redo
            | CommandId::FindKeycode
            | CommandId::ClearKeys
            | CommandId::EditKey
            | CommandId::WriteKeyboard
    )
}

/// Spike-only bindings. Undo, redo, find, clear and edit keys, and quit come from `menus`.
fn keymap() -> Vec<KeyBinding> {
    let board = Some("Board");
    let search = Some("Search");
    let mut b = vec![
        KeyBinding::new("escape", Close, None),
        KeyBinding::new("left", PrevLayer, board),
        KeyBinding::new("right", NextLayer, board),
        KeyBinding::new("enter", Confirm, search),
        KeyBinding::new("down", HitNext, search),
        KeyBinding::new("up", HitPrev, search),
        KeyBinding::new("cmd-shift-k", WriteToKeyboard, None),
        KeyBinding::new("cmd-enter", Approve, Some("ApplySheet")),
        KeyBinding::new("escape", Close, Some("ApplySheet")),
    ];
    for (i, key) in ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"]
        .into_iter()
        .enumerate()
    {
        b.push(KeyBinding::new(key, SelectLayer(i), board));
    }
    b.extend(text_input::bindings());
    b
}

/// The window close button refuses while a keyboard write runs.
fn guard_window(window: &mut Window, cx: &App) {
    window.on_window_should_close(cx, |_, cx| quit_or_restart_allowed(cx));
}

/// Quit and Restart refuse while a keyboard write runs. Terminations GPUI
/// cannot cancel (Dock Quit, logout) wait for the write instead.
fn install_guards(cx: &mut App) {
    cx.set_global(Writes::default());
    cx.set_global(Notice::default());
    cx.on_action(|_: &Quit, cx| {
        if quit_or_restart_allowed(cx) {
            cx.quit();
        }
    });
    cx.on_action(|_: &Restart, cx| {
        if quit_or_restart_allowed(cx) {
            cx.restart();
        }
    });
    let guard = cx.global::<Writes>().0.clone();
    // GPUI awaits the returned future for only 200 ms, so the wait blocks
    // here, before the future is built. The worker thread does not need the
    // main thread, so the write finishes meanwhile.
    cx.on_app_quit(move |_| {
        if !apply::wait_for_writes(&guard, apply::TERMINATE_WAIT) {
            log::error!(
                "quit after {:?} with a keyboard write running",
                apply::TERMINATE_WAIT
            );
        }
        async {}
    })
    .detach();
}

fn main() {
    trace("main");
    env_logger::init();
    // P0 scope: always the simulator. Real HID selection (VILE_REAL_HID, release builds) lands in WP4.1; remove this comment then.
    apply::install_simulator();
    let started = Instant::now();
    let path = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("../../tests/fixtures/corne.vil"));
    let mut session = Session::new();
    if let Err(e) = session.open_path(&path) {
        eprintln!("open {}: {e}", path.display());
        std::process::exit(1);
    }
    // Same definition cache the Tauri app uses, for real geometry (read only).
    if let Some(home) = std::env::var_os("HOME") {
        session.set_cache_dir(
            PathBuf::from(home)
                .join("Library/Application Support/com.eduardocorrea.vile/definitions"),
        );
    }
    let view = session.view().expect("open document");
    log::info!("document ready after {:?}", started.elapsed());

    trace("doc_ready");
    application().run(move |cx: &mut App| {
        trace("launched");
        cx.bind_keys(keymap());
        install_guards(cx);
        let platform = menus::current_platform();
        cx.bind_keys(menus::bindings(platform, spike_supports, cx));
        menus::install_handlers(cx);
        cx.set_menus(menus::build_menus(
            platform,
            spike_supports,
            |_| false,
            false,
        ));
        let bounds = Bounds::centered(None, size(px(1100.), px(760.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            },
            move |window, cx| cx.new(|cx| Spike::new(session, view, window, cx)),
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}

// In-crate tests: vile-desktop is a binary crate, so an integration test under
// `tests/` could not reach `install_guards` without adding a lib target.
#[cfg(test)]
mod quit_guard_tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use gpui::{Empty, TestAppContext};
    use vile_app_core::guards::WRITE_RUNNING_TEXT;

    use super::*;

    struct Blank;
    impl Render for Blank {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            Empty
        }
    }

    fn notice(cx: &TestAppContext) -> Option<SharedString> {
        cx.read_global::<Notice, _>(|n, _| n.0.clone())
    }

    #[gpui::test]
    fn write_holds_quit_close_and_restart(cx: &mut TestAppContext) {
        cx.update(install_guards);
        let restarts = Rc::new(Cell::new(0));
        let counter = restarts.clone();
        cx.update(|cx| {
            cx.on_app_restart(move |_| counter.set(counter.get() + 1))
                .detach()
        });
        let window = cx.add_window(|window, cx| {
            guard_window(window, cx);
            Blank
        });
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);

        let token = vcx.read_global::<Writes, _>(|w, _| w.0.begin());
        vcx.dispatch_action(Quit);
        assert_eq!(
            vcx.read_global::<Notice, _>(|n, _| n.0.clone()).as_deref(),
            Some(WRITE_RUNNING_TEXT)
        );
        vcx.dispatch_action(Restart);
        assert_eq!(restarts.get(), 0, "restart ran during a write");
        assert!(!vcx.simulate_close(), "window closed during a write");
        assert!(cx.windows().contains(&window.into()));

        drop(token);
        cx.update(|cx| cx.set_global(Notice::default()));
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        vcx.dispatch_action(Quit);
        assert_eq!(notice(cx), None, "quit refused with no write running");
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        vcx.dispatch_action(Restart);
        assert_eq!(restarts.get(), 1, "restart did not reach the platform");
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        assert!(vcx.simulate_close(), "window refused to close when idle");
    }

    #[test]
    fn terminate_wait_returns_when_the_write_ends() {
        let guard = vile_app_core::guards::WriteGuard::new();
        let token = guard.begin();
        assert!(!apply::wait_for_writes(
            &guard,
            std::time::Duration::from_millis(100)
        ));
        let t = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(100));
            drop(token);
        });
        assert!(apply::wait_for_writes(
            &guard,
            std::time::Duration::from_secs(5)
        ));
        t.join().unwrap();
    }
}
