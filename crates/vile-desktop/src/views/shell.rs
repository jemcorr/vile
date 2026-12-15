//! The root view: toolbar, workspace tabs, main area, toast, overlays.
//!
//! Data flow: input becomes a [`Command`]; [`Shell::dispatch`] hands it to the model, runs the
//! returned `Effect`s (see `crate::effects`), syncs the overlays with the model (palette, apply
//! sheet) and re-renders. Async effect results come back through [`Shell::later`] as another
//! model call on the main thread.

use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    AnyWindowHandle, Context, Entity, FocusHandle, InteractiveElement, IntoElement, KeyDownEvent,
    Keystroke, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement,
    Pixels, Render, Role, SharedString, StatefulInteractiveElement, Styled, Subscription, Task,
    Window, div, prelude::*, px, relative,
};
use vile_app_core::app::{AppModel, Command, Effect, KeyTarget, Timer};
use vile_app_core::focus::RegionId;
use vile_app_core::modes::{Mode, Panel};
use vile_app_core::registry::{CommandId, format_shortcut};
use vile_app_core::vim::{Vim, VimKey, VimOut};
use vile_ui::controls::{Button, focus_ring};
use vile_ui::focus::{RegionHost, Roving, RovingKey};
use vile_ui::overlay::{OverlayId, OverlayStack};
use vile_ui::palette::open_palette;
use vile_ui::theme::ActiveTheme;
use vile_ui::toast::{Toast, ToastData};

use super::{
    apply_sheet, board, changes_sheet, inspector, journals_sheet, key_menu, keyboard_picker,
    keycode_dialog, layer_bar, palette, picker, shortcuts_sheet, toolbar, workspaces,
};
use crate::apply::Notice;
use crate::menus;
use crate::startup::{PLATFORM, trace};

pub(super) const APP_MAX_WIDTH: f32 = 1920.;

/// The regions that report focus to the model.
const FOCUS_REGIONS: [RegionId; 9] = [
    RegionId::Board,
    RegionId::Toolbar,
    RegionId::Workspaces,
    RegionId::Ribbon,
    RegionId::Slots,
    RegionId::Editor,
    RegionId::Inspector,
    RegionId::Picker,
    RegionId::Toast,
];

const WORKSPACE_TABS: [(&str, &str, CommandId, Option<Panel>); 6] = [
    ("workspace-keymap", "Keymap", CommandId::PanelKeymap, None),
    (
        "workspace-combos",
        "Combos",
        CommandId::PanelCombos,
        Some(Panel::Combos),
    ),
    (
        "workspace-macros",
        "Macros",
        CommandId::PanelMacros,
        Some(Panel::Macros),
    ),
    (
        "workspace-tap-dances",
        "Tap dances",
        CommandId::PanelTapDances,
        Some(Panel::TapDances),
    ),
    (
        "workspace-key-overrides",
        "Key overrides",
        CommandId::PanelKeyOverrides,
        Some(Panel::KeyOverrides),
    ),
    (
        "workspace-alt-repeat",
        "Alt repeat",
        CommandId::PanelAltRepeat,
        Some(Panel::AltRepeat),
    ),
];

/// Tells the model which region holds focus, when it differs from what the model has: the innermost one (a region whose handle contains
/// no other focused region's handle).
fn report_focus(
    regions: &RegionHost<RegionId>,
    state: &Entity<AppState>,
    window: &mut Window,
    cx: &mut gpui::App,
) {
    let held: Vec<(RegionId, FocusHandle)> = FOCUS_REGIONS
        .into_iter()
        .filter(|r| regions.contains_focused(*r, window, cx))
        .filter_map(|r| regions.handle(r).map(|h| (r, h)))
        .collect();
    let inner = held
        .iter()
        .find(|(_, h)| !held.iter().any(|(_, o)| o != h && h.contains(o, window)))
        .map(|(r, _)| *r);
    if let Some(region) = inner
        && state.read(cx).model.regions.current() != Some(region)
    {
        state.update(cx, |s, _| s.model.dispatch(Command::FocusIn(Some(region))));
    }
}

/// The model, as an entity other views can read and observe.
pub struct AppState {
    /// The headless app model.
    pub model: AppModel,
}

/// The window's root view.
pub struct Shell {
    /// The model.
    pub state: Entity<AppState>,
    /// Sheets, dialogs, popovers and menus of this window.
    pub overlays: OverlayStack,
    /// Focus regions by the core's region ids.
    pub regions: RegionHost<RegionId>,
    /// The board's focus handle (the `Board` region).
    pub board_focus: FocusHandle,
    /// The board view.
    pub board: Entity<board::BoardView>,
    /// The inspector card's focus handle (the `Inspector` region).
    pub inspector_focus: FocusHandle,
    /// The inspector card.
    pub inspector: Entity<inspector::InspectorView>,
    /// The layer bar (heading and ribbon).
    pub layer_bar: Entity<layer_bar::LayerBar>,
    /// The layer menu and rename dialog overlays.
    pub layer_overlays: layer_bar::LayerOverlays,
    /// The key context menu overlay.
    pub key_menu: key_menu::KeyMenu,
    /// The type-a-keycode dialog overlay.
    pub keycode_overlay: keycode_dialog::KeycodeOverlay,
    /// The changes sheet and unsaved dialog overlays.
    pub changes: changes_sheet::ChangesOverlay,
    /// The keyboard picker dialog overlay.
    pub keyboard_picker: keyboard_picker::KeyboardPickerOverlay,
    /// The recovery journals clean-up sheet overlay.
    pub journals: journals_sheet::JournalsOverlay,
    /// The write-to-keyboard apply sheet overlay.
    pub apply: apply_sheet::ApplyOverlay,
    /// The keyboard shortcuts sheet overlay.
    pub shortcuts: shortcuts_sheet::ShortcutsOverlay,
    /// Quit (not just close) when the model's close completes.
    pub quitting: bool,
    /// Vim mode prefix and visual state.
    pub vim: Vim,
    /// Bounds shared by the layer bar, inspector and board.
    pub chrome: Rc<layer_bar::Chrome>,
    /// The keycode picker (bar and popup).
    pub picker: Entity<picker::PickerView>,
    /// The feature workspaces container (`Combos`, `Macros`, `Tap dances`, `Key overrides`,
    /// `Alt repeat`).
    pub workspaces: Entity<workspaces::WorkspacesView>,
    toolbar_focus: FocusHandle,
    workspaces_focus: FocusHandle,
    workspace_tab_handles: Vec<FocusHandle>,
    workspace_tabs_roving: Roving,
    toast_focus: FocusHandle,
    last_visible_regions: Vec<RegionId>,
    blank_press: Option<gpui::Point<Pixels>>,
    window: AnyWindowHandle,
    pub(crate) timers: Vec<(Timer, Task<()>)>,
    pub(crate) update_timer: Option<Task<()>>,
    palette: Option<OverlayId>,
    palette_view: Option<gpui::WeakEntity<vile_ui::palette::Palette>>,
    _palette_sub: Option<Subscription>,
    /// Where `Effect::SaveSettings` writes; `None` skips saving (tests, screenshots).
    pub settings_path: Option<PathBuf>,
    /// Quit after the first frame (`--smoke`).
    pub smoke: bool,
    rendered: bool,
    _observe: Subscription,
}

impl Shell {
    /// A shell over `model`. Call [`Shell::start`] to run the model's start-up effects.
    pub fn new(mut model: AppModel, window: &mut Window, cx: &mut Context<Self>) -> Self {
        if let Some(writes) = cx.try_global::<crate::apply::Writes>() {
            model.set_write_guard(writes.0.clone());
        }
        let state = cx.new(|_| AppState { model });
        let _observe = cx.observe(&state, |_, _, cx| cx.notify());
        let board_focus = cx.focus_handle();
        let toolbar_focus = cx.focus_handle();
        let regions = RegionHost::new();
        let workspaces_focus = cx.focus_handle().tab_stop(true);
        let toast_focus = cx.focus_handle();
        regions.register(RegionId::Board, &board_focus, window, cx);
        regions.register(RegionId::Toolbar, &toolbar_focus, window, cx);
        regions.register(RegionId::Workspaces, &workspaces_focus, window, cx);
        regions.register(RegionId::Toast, &toast_focus, window, cx);
        let inspector_focus = cx.focus_handle();
        regions.register(RegionId::Inspector, &inspector_focus, window, cx);
        window.focus(&board_focus, cx);
        {
            // The close button asks the model first (unsaved guard); `Effect::CloseWindow` closes.
            let this = cx.entity().downgrade();
            window.on_window_should_close(cx, move |window, cx| {
                if !crate::apply::quit_or_restart_allowed(cx) {
                    return false;
                }
                this.update(cx, |s, cx| s.request_close(false, window, cx))
                    .ok();
                false
            });
        }
        let chrome = Rc::new(layer_bar::Chrome::default());
        let ribbon_focus = cx.focus_handle();
        regions.register(RegionId::Ribbon, &ribbon_focus, window, cx);
        let layer_bar = {
            let (state, shell, regions, chrome) = (
                state.clone(),
                cx.entity().downgrade(),
                regions.clone(),
                chrome.clone(),
            );
            cx.new(|cx| layer_bar::LayerBar::new(state, shell, regions, ribbon_focus, chrome, cx))
        };
        let board = {
            let (state, shell, focus) =
                (state.clone(), cx.entity().downgrade(), board_focus.clone());
            let (bar, chrome) = (layer_bar.clone(), chrome.clone());
            cx.new(|cx| board::BoardView::new(state, shell, focus, bar, chrome, cx))
        };
        let inspector = {
            let (state, shell, focus) = (
                state.clone(),
                cx.entity().downgrade(),
                inspector_focus.clone(),
            );
            let chrome = chrome.clone();
            cx.new(|cx| inspector::InspectorView::new(state, shell, focus, chrome, cx))
        };
        let picker = {
            let (state, shell, focus, chrome) = (
                state.clone(),
                cx.entity().downgrade(),
                board_focus.clone(),
                chrome.clone(),
            );
            cx.new(|cx| picker::PickerView::new(state, shell, focus, chrome, window, cx))
        };
        regions.register(
            RegionId::Picker,
            &picker.read(cx).region_focus(),
            window,
            cx,
        );
        let slots_focus = cx.focus_handle();
        let editor_focus = cx.focus_handle();
        regions.register(RegionId::Slots, &slots_focus, window, cx);
        regions.register(RegionId::Editor, &editor_focus, window, cx);
        let workspaces = {
            let (state, shell) = (state.clone(), cx.entity().downgrade());
            cx.new(|cx| {
                workspaces::WorkspacesView::new(
                    state,
                    shell,
                    slots_focus,
                    editor_focus,
                    inspector.clone(),
                    cx,
                )
            })
        };
        let workspace_tab_handles: Vec<FocusHandle> = (0..WORKSPACE_TABS.len())
            .map(|_| cx.focus_handle())
            .collect();
        let workspace_tabs_roving = Roving::new(workspace_tab_handles.clone());
        let mut shell = Self {
            picker,
            workspaces,
            layer_bar,
            layer_overlays: layer_bar::LayerOverlays::default(),
            key_menu: key_menu::KeyMenu::default(),
            keycode_overlay: keycode_dialog::KeycodeOverlay::default(),
            changes: changes_sheet::ChangesOverlay::default(),
            keyboard_picker: keyboard_picker::KeyboardPickerOverlay::default(),
            journals: journals_sheet::JournalsOverlay::default(),
            apply: apply_sheet::ApplyOverlay::default(),
            shortcuts: shortcuts_sheet::ShortcutsOverlay::default(),
            quitting: false,
            vim: Vim::new(),
            chrome,
            board,
            inspector,
            inspector_focus,
            state,
            overlays: OverlayStack::new(),
            regions,
            board_focus,
            toolbar_focus,
            workspaces_focus,
            workspace_tab_handles,
            workspace_tabs_roving,
            toast_focus,
            last_visible_regions: Vec::new(),
            blank_press: None,
            window: window.window_handle(),
            timers: Vec::new(),
            update_timer: None,
            palette: None,
            palette_view: None,
            _palette_sub: None,
            settings_path: None,
            smoke: false,
            rendered: false,
            _observe,
        };
        shell.sync_visible_regions(cx);
        shell
    }

    /// Runs the model's start-up effects (the definition refresh and optional auto-update timer).
    pub fn start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if cx.try_global::<crate::updater::UpdaterGlobal>().is_none() {
            cx.set_global(crate::updater::UpdaterGlobal::default());
        }
        let fx = self.state.update(cx, |s, _| s.model.start());
        self.run_effects(fx, window, cx);
        if self.model(cx).settings.auto_updates && crate::updater::current_support().is_ok() {
            self.schedule_update_check(
                Duration::from_millis(vile_app_core::update::FIRST_CHECK_MS),
                window,
                cx,
            );
        }
    }

    /// The model.
    pub fn model<'a>(&self, cx: &'a gpui::App) -> &'a AppModel {
        &self.state.read(cx).model
    }

    /// The open palette overlay, if any.
    pub fn palette_open(&self) -> bool {
        self.palette.is_some_and(|id| self.overlays.contains(id))
    }

    /// The open palette view, if any.
    pub fn palette_view(&self) -> Option<Entity<vile_ui::palette::Palette>> {
        self.palette_view.as_ref().and_then(|p| p.upgrade())
    }

    /// Sends one command to the model and runs what it asks for.
    pub fn dispatch(&mut self, cmd: Command, window: &mut Window, cx: &mut Context<Self>) {
        let fx = self.state.update(cx, |s, _| s.model.dispatch(cmd));
        self.after(fx, window, cx);
    }

    /// Runs a document operation directly from a feature editor and processes its effects.
    pub fn apply_op(
        &mut self,
        op: vile_session::OpDto,
        done: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let (ok, fx) = self.state.update(cx, |s, _| s.model.apply_op(op, done));
        self.after(fx, window, cx);
        ok
    }

    /// Refreshes toast visibility and regions when a child view updated toast text directly.
    pub fn sync_toast(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.sync_visible_regions(cx);
        cx.notify();
    }

    /// Returns the currently selected workspace tab index (`0` = Keymap, `1..=5` = feature panels).
    pub fn active_workspace_tab(&self, cx: &gpui::App) -> usize {
        let m = self.model(cx);
        if !m.ui.canvas_panel {
            return 0;
        }
        WORKSPACE_TABS
            .iter()
            .position(|(_, _, _, p)| *p == Some(m.ui.panel))
            .unwrap_or(0)
    }

    /// Returns the focus handle of the currently active workspace tab.
    pub fn active_workspace_focus(&self, cx: &gpui::App) -> FocusHandle {
        self.workspace_tab_handles
            .get(self.active_workspace_tab(cx))
            .cloned()
            .unwrap_or_else(|| self.workspaces_focus.clone())
    }

    pub(crate) fn after(&mut self, fx: Vec<Effect>, window: &mut Window, cx: &mut Context<Self>) {
        self.run_effects(fx, window, cx);
        self.sync_overlays(window, cx);
        self.state.update(cx, |_, cx| cx.notify());
        cx.notify();
    }

    /// Runs `f` on the model on the main thread soon, with this window, then its effects.
    /// Async effect results (device reads, dialogs, jobs) come back through here.
    pub fn later(
        &self,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut AppModel) -> Vec<Effect> + 'static,
    ) {
        let handle = self.window;
        let this = cx.entity().downgrade();
        cx.defer(move |cx| {
            let _ = handle.update(cx, |_, window, cx| {
                if let Some(this) = this.upgrade() {
                    this.update(cx, |s, cx| {
                        let fx = s.state.update(cx, |st, _| f(&mut st.model));
                        s.after(fx, window, cx);
                    });
                }
            });
        });
    }

    /// Opens or closes the overlays that follow model state.
    fn sync_overlays(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let palette_mode = self.model(cx).ui.mode == Mode::Palette;
        if palette_mode && !self.palette_open() {
            let provider = palette::Provider {
                state: self.state.clone(),
                shell: cx.entity().downgrade(),
            };
            let (id, view) = open_palette(&self.overlays, provider, palette::texts(), window, cx);
            // The overlay closes itself on Escape and on a run; leaving palette mode in the
            // model follows when the palette view goes away, however it closed.
            let sub = cx.observe_release_in(&view, window, |this, _, window, cx| {
                this.palette = None;
                if this.model(cx).ui.mode == Mode::Palette {
                    this.dispatch(palette::escape(), window, cx);
                }
            });
            self.palette = Some(id);
            self.palette_view = Some(view.downgrade());
            self._palette_sub = Some(sub);
        } else if !palette_mode && let Some(id) = self.palette.take() {
            self.overlays.close(id, window, cx);
            self._palette_sub = None;
        }
        self.layer_overlays
            .sync(&self.overlays, &self.state, &self.board_focus, window, cx);
        self.key_menu
            .sync(&self.overlays, &self.state, &self.board_focus, window, cx);
        self.keycode_overlay
            .sync(&self.overlays, &self.state, &self.board_focus, window, cx);
        self.changes
            .sync(&self.overlays, &self.state, &self.board_focus, window, cx);
        self.keyboard_picker
            .sync(&self.overlays, &self.state, &self.board_focus, window, cx);
        self.journals
            .sync(&self.overlays, &self.state, &self.board_focus, window, cx);
        self.apply
            .sync(&self.overlays, &self.state, &self.board_focus, window, cx);
        self.shortcuts
            .sync(&self.overlays, &self.state, &self.board_focus, window, cx);
        let m = self.model(cx);
        if m.sheets.unsaved.is_none() && m.sheets.after_save.is_none() {
            self.quitting = false;
        }
        self.sync_visible_regions(cx);
    }

    fn sync_visible_regions(&mut self, cx: &mut gpui::App) {
        let m = self.model(cx);
        let interactive = m.toast_visible
            && !m.pending_shown()
            && m.toast
                .as_ref()
                .is_some_and(|t| t.error || t.sticky || t.action.is_some());
        let has_board = m.view().is_some_and(|v| v.board.is_some());
        let tools_visible =
            has_board && (!m.ui.canvas_panel || !m.active_feature_path().is_empty());
        let mut visible = vec![RegionId::Toolbar, RegionId::Workspaces];
        if m.ui.canvas_panel {
            visible.push(RegionId::Slots);
            visible.push(RegionId::Editor);
        } else {
            visible.push(RegionId::Ribbon);
            visible.push(RegionId::Board);
        }
        if tools_visible && m.ui.side_visible {
            visible.push(RegionId::Inspector);
        }
        if tools_visible {
            visible.push(RegionId::Picker);
        }
        if interactive {
            visible.push(RegionId::Toast);
        }
        if visible == self.last_visible_regions {
            return;
        }
        self.last_visible_regions = visible.clone();
        self.state.update(cx, |s, _| {
            s.model.dispatch(Command::RegionsVisible(visible))
        });
    }

    /// Close Window or Quit (`quit`) through the model's unsaved guard (`requestClose`).
    pub fn request_close(&mut self, quit: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.quitting = quit;
        self.dispatch(Command::RequestClose, window, cx);
    }

    /// A modal sheet, dialog or mode is open.
    pub fn modal_open(&self, cx: &gpui::App) -> bool {
        self.model(cx).modal_open() || self.overlays.modal_open()
    }

    fn run_command(&mut self, a: &menus::RunCommand, window: &mut Window, cx: &mut Context<Self>) {
        if a.id == CommandId::Save && self.model(cx).sheets.review.is_some() {
            self.dispatch(Command::ConfirmSave, window, cx);
            return;
        }
        // The shortcut that opened the palette or the shortcuts sheet closes it again.
        if self.repeats_open(a.id, cx) {
            let close = match a.id {
                CommandId::Palette => palette::escape(),
                _ => Command::CloseShortcuts,
            };
            self.dispatch(close, window, cx);
            return;
        }
        if a.id == CommandId::SelectAll
            && self.model(cx).ui.canvas_panel
            && self.model(cx).regions.current() == Some(RegionId::Slots)
        {
            self.workspaces.update(cx, |w, cx| w.select_all(window, cx));
            return;
        }
        self.dispatch(Command::Menu(a.id), window, cx);
    }

    /// `id` is the command that opened the palette or the shortcuts sheet, and that is open.
    fn repeats_open(&self, id: CommandId, cx: &gpui::App) -> bool {
        let m = self.model(cx);
        match id {
            CommandId::Palette => m.ui.mode == Mode::Palette,
            CommandId::Shortcuts => m.sheets.showing_shortcuts,
            _ => false,
        }
    }

    fn toast(&self, cx: &mut Context<Self>) -> Option<Toast> {
        let m = self.model(cx);
        let busy = m.pending_shown();
        let t = m.toast.clone();
        if !(m.toast_visible || busy) {
            return None;
        }
        let mut data = if busy {
            ToastData::new("Working…", "Dismiss message")
        } else {
            let t = t.clone()?;
            let mut d = ToastData::new(t.text, "Dismiss message")
                .error(t.error)
                .dismissible(t.error || t.sticky);
            if !t.detail.is_empty() {
                d = d.detail(t.detail);
            }
            d
        };
        if !busy && let Some(action) = t.as_ref().and_then(|t| t.action.as_ref()) {
            let shell = cx.entity().downgrade();
            data = data.action(action.label().to_string(), move |window, cx| {
                shell
                    .update(cx, |s, cx| s.dispatch(Command::ToastAction, window, cx))
                    .ok();
            });
        }
        let shell = cx.entity().downgrade();
        Some(
            Toast::new("toast", data)
                .visible(true)
                .on_dismiss(move |_, window, cx| {
                    shell
                        .update(cx, |s, cx| s.dispatch(Command::DismissToast, window, cx))
                        .ok();
                }),
        )
    }

    fn empty_state(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let c = cx.theme().colors.clone();
        let m = cx.theme().metrics.clone();
        fn run(
            id: CommandId,
            cx: &mut Context<Shell>,
        ) -> impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static {
            cx.listener(move |this, _: &gpui::ClickEvent, window, cx| {
                this.dispatch(Command::Run(id), window, cx)
            })
        }
        let open = run(CommandId::Open, cx);
        let read = run(CommandId::OpenKeyboard, cx);
        let shortcut = |id| {
            div()
                .text_size(m.font_size_xs)
                .text_color(c.text_muted)
                .child(format_shortcut(id, PLATFORM))
        };
        // The board's focus handle sits here while there is no board, so the window has a focus
        // path (and shortcuts reach the shell) with nothing open.
        div()
            .id("empty-state")
            .debug_selector(|| "empty-state".into())
            .flex_1()
            .track_focus(&self.board_focus)
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(m.space_3)
            .px(m.space_5)
            .child(
                div()
                    .id("empty-heading")
                    .role(Role::Heading)
                    .aria_level(1)
                    .text_size(px(24.))
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_center()
                    .text_color(c.text)
                    .child("Edit your keyboard visually."),
            )
            .child(
                div()
                    .id("empty-actions")
                    .debug_selector(|| "empty-actions".into())
                    .flex()
                    .max_w_full()
                    .flex_wrap()
                    .justify_center()
                    .gap(m.space_2)
                    .child(
                        Button::new("empty-open", "Open a Vial layout")
                            .gap(px(13.))
                            .key_hint(shortcut(CommandId::Open))
                            .on_click(move |e, w, cx| open(e, w, cx)),
                    )
                    .child(
                        Button::new("empty-read", "Read a keyboard")
                            .gap(px(13.))
                            .key_hint(shortcut(CommandId::OpenKeyboard))
                            .on_click(move |e, w, cx| read(e, w, cx)),
                    ),
            )
    }
}

/// Runs a `RunCommand` that no window's dispatch path handled (the app-level fallback from
/// `menus::install_handlers`): it goes to the first shell window, behind the same modal guard.
pub fn run_global(a: &menus::RunCommand, cx: &mut gpui::App) {
    let Some(handle) = cx.windows().into_iter().find_map(|w| w.downcast::<Shell>()) else {
        return;
    };
    handle
        .update(cx, |shell, window, cx| {
            let save_in_review = a.id == CommandId::Save && shell.model(cx).sheets.review.is_some();
            if shell.modal_open(cx)
                && !menus::modal_allows(a)
                && !save_in_review
                && !shell.repeats_open(a.id, cx)
            {
                return;
            }
            shell.run_command(a, window, cx);
        })
        .ok();
}

/// Sends Close Window (or Quit) to the active shell window, else the first one, through the
/// unsaved guard. False when no shell window exists.
pub fn request_close_active(quit: bool, cx: &mut gpui::App) -> bool {
    let shells: Vec<_> = cx
        .windows()
        .into_iter()
        .filter_map(|w| w.downcast::<Shell>())
        .collect();
    let active = cx.active_window();
    let Some(handle) = shells
        .iter()
        .find(|h| Some(h.window_id()) == active.map(|a| a.window_id()))
        .or(shells.first())
        .copied()
    else {
        return false;
    };
    handle
        .update(cx, |shell, window, cx| {
            if quit
                && !shell.model(cx).writing()
                && !shell.model(cx).view().is_some_and(|v| v.dirty)
                && !shell.model(cx).has_drafts()
            {
                // Clean: quit outright (also covers a busy model, which ignores the close).
                cx.quit();
                return;
            }
            shell.request_close(quit, window, cx);
        })
        .is_ok()
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.rendered {
            self.rendered = true;
            trace("first_render");
            let smoke = self.smoke;
            window.on_next_frame(move |_, cx| {
                trace("next_frame");
                if smoke {
                    cx.quit();
                }
            });
        }
        // Svelte's `focusin` handler: the model follows where focus is. GPUI's focus-in
        // listeners need an active window, so the shell reads the focus on every frame.
        self.sync_visible_regions(cx);
        report_focus(&self.regions, &self.state, window, cx);
        let c = cx.theme().colors.clone();
        let m = cx.theme().metrics.clone();
        let font_family = cx.theme().ui_font.clone();
        let app_max_width = px(APP_MAX_WIDTH);
        let state = self.state.clone();
        let (has_board, canvas_panel, panel, busy, warnings) = {
            let model = &state.read(cx).model;
            (
                model.view().is_some_and(|v| v.board.is_some()),
                model.ui.canvas_panel,
                model.ui.panel,
                model.busy(),
                model.view().map(|v| v.warnings.clone()).unwrap_or_default(),
            )
        };
        let viewport_w = f32::from(window.viewport_size().width);
        let vim_badge: Option<SharedString> = if !state.read(cx).model.settings.vim_mode {
            None
        } else if self.vim.visual() {
            Some("VISUAL".into())
        } else {
            self.vim.pending().map(|p| format!("{p}…").into())
        };
        let toolbar = div()
            .track_focus(&self.toolbar_focus)
            .child(toolbar::render(&state, viewport_w, vim_badge, cx));
        let main = if !has_board {
            self.empty_state(cx).into_any_element()
        } else {
            let active_tab = self.active_workspace_tab(cx);
            self.workspace_tabs_roving.sync(window);
            let mut tabs = div()
                .id("workspaces")
                .debug_selector(|| "workspaces".into())
                .track_focus(&self.workspaces_focus)
                .role(Role::TabList)
                .aria_label("Workspace panels")
                .flex()
                .items_center()
                .max_w_full()
                .flex_wrap()
                .gap(m.space_1)
                .p(m.space_1)
                .bg(c.surface_sunken)
                .border_1()
                .border_color(c.border)
                .rounded(px(9.));
            for (ix, (selector, label, cmd, tab_panel)) in WORKSPACE_TABS.iter().enumerate() {
                let selected = match tab_panel {
                    None => !canvas_panel,
                    Some(p) => canvas_panel && panel == *p,
                };
                let handle = self.workspace_tab_handles[ix].clone();
                let cmd = *cmd;
                let sel_name = *selector;
                tabs = tabs.child(
                    div()
                        .id(sel_name)
                        .debug_selector(move || sel_name.into())
                        .role(Role::Tab)
                        .aria_label(*label)
                        .aria_selected(selected)
                        .track_focus(&handle)
                        .flex_none()
                        .flex()
                        .items_center()
                        .min_h(m.control_height)
                        .px(if viewport_w <= 1100. {
                            m.space_2
                        } else {
                            m.space_3
                        })
                        .py(m.space_1)
                        .rounded(m.radius_control)
                        .border_1()
                        .border_color(if selected {
                            c.border_strong
                        } else {
                            gpui::transparent_black()
                        })
                        .focus_visible(move |s| focus_ring(s, c.focus_ring))
                        .cursor_pointer()
                        .hover(|s| s.bg(c.control_hover).text_color(c.text))
                        .when(selected, |d| d.bg(c.control))
                        .text_size(m.font_size_sm)
                        .text_color(if selected { c.text } else { c.text_muted })
                        .child(*label)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.workspace_tabs_roving.focus_index(ix, window, cx);
                            this.dispatch(Command::Run(cmd), window, cx);
                        })),
                );
            }
            if let Some(h) = self.workspace_tab_handles.get(active_tab) {
                let _ = h.clone().tab_stop(true);
            }
            let tabs = tabs.on_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
                let Some(key) = RovingKey::from_keystroke(&e.keystroke) else {
                    return;
                };
                let cur = this
                    .workspace_tab_handles
                    .iter()
                    .position(|h| h.is_focused(window));
                let Some(cur) = cur else {
                    return;
                };
                let len = WORKSPACE_TABS.len();
                let next = match key {
                    RovingKey::Left => (cur + len - 1) % len,
                    RovingKey::Right => (cur + 1) % len,
                    RovingKey::Home => 0,
                    RovingKey::End => len - 1,
                    _ => return,
                };
                cx.stop_propagation();
                this.workspace_tabs_roving.focus_index(next, window, cx);
                this.dispatch(Command::Run(WORKSPACE_TABS[next].2), window, cx);
            }));
            let area = if canvas_panel {
                self.workspaces.clone().into_any_element()
            } else {
                div()
                    .id("board-area")
                    .flex_1()
                    .min_w_0()
                    .pt(m.space_4)
                    .px(board::board_inset(window.viewport_size().width))
                    .flex()
                    .flex_col()
                    .child(self.board.clone())
                    .into_any_element()
            };
            let context = div()
                .id("canvas-context")
                .debug_selector(|| "canvas-context".into())
                .flex()
                .flex_none()
                .items_center()
                .min_h(px(80.))
                .px(m.space_5)
                .py(m.space_3)
                .border_b_1()
                .border_color(c.border)
                .child(tabs);
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .child(context)
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .flex()
                        .flex_row()
                        .relative()
                        .child(area)
                        .when(!canvas_panel, |d| d.child(self.inspector.clone()))
                        .child(self.picker.clone()),
                )
                .into_any_element()
        };
        let toast = self.toast(cx);
        let notice = cx.try_global::<Notice>().and_then(|n| n.0.clone());
        let this = cx.entity();
        div()
            .id("root")
            // A menu click or shortcut must not change the document behind a sheet.
            // ⌘S inside the changes sheet confirms the save (`keys.rs`), so it passes the guard.
            .capture_action(move |a: &menus::RunCommand, _, cx| {
                let shell = this.read(cx);
                let save_in_review =
                    a.id == CommandId::Save && shell.model(cx).sheets.review.is_some();
                if shell.modal_open(cx)
                    && !menus::modal_allows(a)
                    && !save_in_review
                    && !shell.repeats_open(a.id, cx)
                {
                    cx.stop_propagation();
                }
            })
            .on_action(cx.listener(Self::run_command))
            .capture_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
                if !this.model(cx).settings.vim_mode {
                    this.vim.reset();
                    return;
                }
                if this.model(cx).busy() || this.model(cx).writing() {
                    return;
                }
                if window
                    .context_stack()
                    .iter()
                    .any(|c| c.contains("TextInput"))
                {
                    return;
                }
                let m = e.keystroke.modifiers;
                let k = VimKey {
                    key: &e.keystroke.key,
                    shift: m.shift,
                    ctrl: m.control,
                    alt: m.alt,
                    cmd: m.platform || m.function,
                };
                let before = this.vim.clone();
                let out = this.vim.feed(&k);
                if this.vim != before {
                    cx.notify();
                }
                match out {
                    VimOut::Pass => {}
                    VimOut::Consumed => {
                        cx.stop_propagation();
                    }
                    VimOut::Keystroke { key, extend } => {
                        cx.stop_propagation();
                        let shift = extend
                            && !matches!(
                                this.model(cx).regions.current(),
                                Some(
                                    RegionId::Ribbon
                                        | RegionId::Workspaces
                                        | RegionId::Toolbar
                                        | RegionId::Toast
                                )
                            );
                        let modifiers = Modifiers {
                            shift,
                            ..Default::default()
                        };
                        dispatch_later(window, cx, key, modifiers);
                    }
                    VimOut::Shortcut {
                        key,
                        primary,
                        shift,
                    } => {
                        cx.stop_propagation();
                        let mac = cfg!(target_os = "macos");
                        let modifiers = Modifiers {
                            platform: primary && mac,
                            control: primary && !mac,
                            shift,
                            ..Default::default()
                        };
                        dispatch_later(window, cx, key, modifiers);
                    }
                    VimOut::Run(id) => {
                        cx.stop_propagation();
                        this.dispatch(Command::Run(id), window, cx);
                    }
                    VimOut::OpenPicker => {
                        cx.stop_propagation();
                        this.picker.update(cx, |p, cx| p.open_basic(window, cx));
                    }
                    VimOut::LayerStep(step) => {
                        cx.stop_propagation();
                        let Some(count) = this
                            .model(cx)
                            .view()
                            .map(|v| v.layer_count)
                            .filter(|&n| n > 0)
                        else {
                            return;
                        };
                        let n = count as isize;
                        let to = (this.model(cx).ui.layer as isize + step as isize).rem_euclid(n)
                            as usize;
                        this.dispatch(Command::RunArg(CommandId::GoToLayer, to), window, cx);
                    }
                }
            }))
            .on_action(|_: &menus::About, window, cx| menus::show_about(window, cx))
            .on_action(cx.listener(|this, _: &menus::CloseWindow, window, cx| {
                if crate::apply::quit_or_restart_allowed(cx) {
                    this.request_close(false, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &crate::Quit, window, cx| {
                if !crate::apply::quit_or_restart_allowed(cx) {
                    return;
                }
                if !this.model(cx).writing()
                    && !this.model(cx).view().is_some_and(|v| v.dirty)
                    && !this.model(cx).has_drafts()
                {
                    cx.quit();
                } else {
                    this.request_close(true, window, cx);
                }
            }))
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
                this.blank_press = None;
                if !this.overlays.is_empty() {
                    return;
                }
                if e.keystroke.key == "escape" {
                    if this.picker.read(cx).is_open() {
                        this.picker.update(cx, |p, cx| p.escape(window, cx));
                        cx.stop_propagation();
                        return;
                    }
                    if let Some(key) = board::key_like(e) {
                        this.dispatch(
                            Command::Key {
                                key,
                                target: KeyTarget::Control,
                            },
                            window,
                            cx,
                        );
                    }
                    return;
                }
                if matches!(e.keystroke.key.as_str(), "up" | "down" | "left" | "right")
                    && !this.picker.read(cx).is_open()
                    && !this.modal_open(cx)
                    && !matches!(
                        this.model(cx).regions.current(),
                        Some(
                            RegionId::Ribbon
                                | RegionId::Picker
                                | RegionId::Workspaces
                                | RegionId::Slots
                                | RegionId::Editor
                                | RegionId::Toast
                        )
                    )
                    && let Some(key) = board::key_like(e)
                {
                    this.dispatch(
                        Command::Key {
                            key,
                            target: KeyTarget::Control,
                        },
                        window,
                        cx,
                    );
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, e: &MouseDownEvent, _, cx| {
                    if e.click_count <= 1
                        && !this.modal_open(cx)
                        && this.overlays.is_empty()
                        && !this.picker.read(cx).is_open()
                        && !this.model(cx).busy()
                    {
                        this.blank_press = Some(e.position);
                    } else {
                        this.blank_press = None;
                    }
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, _, _, _| {
                    this.blank_press = None;
                }),
            )
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, _| {
                if let Some(p) = this.blank_press {
                    let dx = f32::from(e.position.x - p.x);
                    let dy = f32::from(e.position.y - p.y);
                    if dx.hypot(dy) > 6.0 {
                        this.blank_press = None;
                    }
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, e: &MouseUpEvent, window, cx| {
                    let Some(p) = this.blank_press.take() else {
                        return;
                    };
                    let dx = f32::from(e.position.x - p.x);
                    let dy = f32::from(e.position.y - p.y);
                    if dx.hypot(dy) <= 6.0
                        && e.click_count <= 1
                        && !this.modal_open(cx)
                        && this.overlays.is_empty()
                        && !this.picker.read(cx).is_open()
                        && !this.model(cx).busy()
                    {
                        this.dispatch(Command::BlankClick, window, cx);
                    }
                }),
            )
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .items_center()
            .bg(c.background)
            .text_color(c.text)
            .font_family(font_family)
            .text_size(m.font_size_base)
            .line_height(relative(m.line_height_base))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .w_full()
                    .max_w(app_max_width)
                    .flex()
                    .flex_col()
                    .min_h_0()
                    .child(toolbar)
                    .child(main)
                    .when(busy, |d| {
                        d.child(
                            div()
                                .id("busy-inert")
                                .debug_selector(|| "busy-inert".into())
                                .absolute()
                                .inset_0()
                                .occlude(),
                        )
                    }),
            )
            .when(!warnings.is_empty(), |d| {
                d.child(
                    div()
                        .id("core-warnings")
                        .debug_selector(|| "core-warnings".into())
                        .role(Role::Status)
                        .w_full()
                        .max_w(app_max_width)
                        .px_4()
                        .py_1()
                        .text_xs()
                        .text_color(c.warning)
                        .child(warnings.join(" · ")),
                )
            })
            .when_some(notice, |d, n: SharedString| {
                d.child(
                    div()
                        .w_full()
                        .max_w(app_max_width)
                        .px_4()
                        .text_color(c.danger)
                        .child(n),
                )
            })
            .when_some(toast, |d, t| {
                d.child(
                    div()
                        .id("toast-host")
                        .debug_selector(|| "toast-host".into())
                        .track_focus(&self.toast_focus)
                        .absolute()
                        .bottom(m.space_5)
                        .right(m.space_5)
                        .child(t),
                )
            })
            .child(self.overlays.render(window, cx))
    }
}

/// Dispatches a synthesized keystroke after the current key dispatch ends, so vim keys reach the
/// focused view as the navigation key or shortcut they stand for.
fn dispatch_later(
    window: &mut Window,
    cx: &mut gpui::App,
    key: &'static str,
    modifiers: Modifiers,
) {
    window.defer(cx, move |window, cx| {
        window.dispatch_keystroke(
            Keystroke {
                modifiers,
                key: key.into(),
                key_char: None,
            },
            cx,
        );
    });
}
