//! Two-column feature slot list with selection, keyboard navigation, context menu, and
//! drag-and-drop (`FeatureSlotList.svelte`).

use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::rc::Rc;

use gpui::{
    AnyElement, App, Bounds, Context, FocusHandle, InteractiveElement, IntoElement, KeyDownEvent,
    ModifiersChangedEvent, MouseButton, MouseDownEvent, ParentElement, Pixels, Point, Render, Role,
    SharedString, StatefulInteractiveElement, Styled, Window, canvas, div, point, prelude::*, px,
};
use vile_app_core::registry::Platform;
use vile_app_core::slot_menu::{SlotCell, SlotMenuContext, SlotMenuId, SlotMenuItem, slot_menu};
use vile_app_core::slots::SlotKind;
use vile_session::dto::ClipboardDto;
use vile_ui::dnd::{DragMode, DraggableExt, DropTargetExt};
use vile_ui::overlay::{ContextMenu, MenuItem};
use vile_ui::theme::ActiveTheme;
use vile_ui::tooltip::Tooltip;

use super::field::changed_dot;

/// One row/cell in [`FeatureSlotList`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlotItem {
    /// Slot index in the feature array.
    pub index: usize,
    /// Primary summary label (empty string when empty).
    pub title: String,
    /// True when the slot holds no feature data.
    pub empty: bool,
    /// True when this slot is disabled (key overrides and alt-repeat keys).
    pub disabled: bool,
    /// True when modified relative to the active comparison base.
    pub changed: bool,
}

/// Payload carried when dragging one feature slot onto another.
#[derive(Clone)]
pub struct SlotDrag {
    /// Feature family identifier (`SlotKind::id`).
    pub kind: &'static str,
    /// Dragged source slot index.
    pub from: usize,
    /// Label rendered in the floating ghost.
    pub title: String,
    /// Live mode chip ("Swap", "Move", or "Copy") refreshed on `drag_move` / modifier changes.
    pub mode_chip: Rc<RefCell<String>>,
}

/// Callback opened by the host (`Shell` or test harness) to display a slot context menu.
pub type OpenMenuFn = Rc<dyn Fn(Point<Pixels>, ContextMenu, &FocusHandle, &mut Window, &mut App)>;
/// Callback fired when a slot is selected (`(index, creating_new)`).
pub type SelectSlotFn = Rc<dyn Fn(usize, bool, &mut Window, &mut App)>;
/// Callback fired when Enter is pressed on a set slot (`index`).
pub type EnterSlotFn = Rc<dyn Fn(usize, &mut Window, &mut App)>;
/// Callback fired when a context menu or keyboard slot command runs.
pub type SlotActionFn = Rc<dyn Fn(SlotMenuId, Vec<usize>, &mut Window, &mut App)>;
/// Callback fired to swap two slots.
pub type SwapSlotsFn = Rc<dyn Fn(usize, usize, &mut Window, &mut App)>;
/// Callback fired to copy slot(s) to destination slot(s).
pub type CopySlotsToFn = Rc<dyn Fn(Vec<usize>, Vec<usize>, &mut Window, &mut App)>;
/// Callback fired when an edit/selection is blocked by an unapplied draft.
pub type BlockedFn = Rc<dyn Fn(&'static str, &mut Window, &mut App)>;
/// Callback fired with a plain-text reason message (e.g. empty clipboard on paste).
pub type ReasonFn = Rc<dyn Fn(&str, &mut Window, &mut App)>;

/// Host hooks supplied when creating or syncing a [`FeatureSlotList`].
#[derive(Clone)]
pub struct SlotListHooks {
    pub on_select: SelectSlotFn,
    pub on_enter: EnterSlotFn,
    pub on_action: SlotActionFn,
    pub on_swap: SwapSlotsFn,
    pub on_copy_to: CopySlotsToFn,
    pub on_blocked: BlockedFn,
    pub on_reason: ReasonFn,
    pub open_menu: OpenMenuFn,
}

impl Default for SlotListHooks {
    fn default() -> Self {
        Self {
            on_select: Rc::new(|_, _, _, _| {}),
            on_enter: Rc::new(|_, _, _| {}),
            on_action: Rc::new(|_, _, _, _| {}),
            on_swap: Rc::new(|_, _, _, _| {}),
            on_copy_to: Rc::new(|_, _, _, _| {}),
            on_blocked: Rc::new(|_, _, _| {}),
            on_reason: Rc::new(|_, _, _| {}),
            open_menu: Rc::new(|_, _, _, _, _| {}),
        }
    }
}

/// Two-column vertical-major feature slot list (`FeatureSlotList.svelte`).
pub struct FeatureSlotList {
    kind: SlotKind,
    platform: Platform,
    items: Vec<SlotItem>,
    selected: usize,
    picked: BTreeSet<usize>,
    anchor: Option<usize>,
    swap_from: Option<usize>,
    hovered: Option<usize>,
    focused: Option<usize>,
    held: Option<usize>,
    drop_over: Option<usize>,
    drop_mode: Rc<RefCell<Option<(usize, String)>>>,
    alt_held: Rc<Cell<bool>>,
    clipboard: Option<ClipboardDto>,
    draft_blocked: bool,
    handles: Vec<FocusHandle>,
    bounds: Rc<RefCell<Vec<Bounds<Pixels>>>>,
    root_focus: FocusHandle,
    hooks: SlotListHooks,
}

impl FeatureSlotList {
    /// Creates an empty slot list for `kind`.
    pub fn new(
        kind: SlotKind,
        platform: Platform,
        root_focus: FocusHandle,
        hooks: SlotListHooks,
        cx: &mut Context<Self>,
    ) -> Self {
        let _ = cx;
        Self {
            kind,
            platform,
            items: Vec::new(),
            selected: 0,
            picked: BTreeSet::new(),
            anchor: None,
            swap_from: None,
            hovered: None,
            focused: None,
            held: None,
            drop_over: None,
            drop_mode: Rc::new(RefCell::new(None)),
            alt_held: Rc::new(Cell::new(false)),
            clipboard: None,
            draft_blocked: false,
            handles: Vec::new(),
            bounds: Rc::new(RefCell::new(Vec::new())),
            root_focus,
            hooks,
        }
    }

    /// Replaces the displayed slots, clipboard summary, and macro draft flag.
    pub fn sync(
        &mut self,
        items: Vec<SlotItem>,
        selected: usize,
        clipboard: Option<ClipboardDto>,
        draft_blocked: bool,
        cx: &mut Context<Self>,
    ) {
        let len = items.len();
        while self.handles.len() < len {
            self.handles.push(cx.focus_handle());
        }
        self.bounds.borrow_mut().resize(len, Bounds::default());
        self.items = items;
        self.clipboard = clipboard;
        self.draft_blocked = draft_blocked;
        if len == 0 {
            self.selected = 0;
            self.picked.clear();
            self.anchor = None;
        } else {
            let clamped = selected.min(len - 1);
            if clamped != self.selected || self.picked.is_empty() {
                self.selected = clamped;
                self.picked.clear();
                self.picked.insert(clamped);
                self.anchor = Some(clamped);
            } else {
                self.picked.retain(|i| *i < len);
                if self.picked.is_empty() {
                    self.picked.insert(clamped);
                }
            }
        }
        if draft_blocked {
            self.clear_drag_state();
        }
        self.sync_tab_stops();
    }

    /// Forces the active slot selection (used when jumping to or revealing a slot).
    pub fn set_selected(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.items.is_empty() {
            return;
        }
        let clamped = index.min(self.items.len() - 1);
        self.selected = clamped;
        self.picked.clear();
        self.picked.insert(clamped);
        self.anchor = Some(clamped);
        self.sync_tab_stops();
        cx.notify();
    }

    /// Active slot index.
    pub fn selected(&self) -> usize {
        self.selected
    }

    /// Selected indices set (`picked`).
    pub fn picked(&self) -> &BTreeSet<usize> {
        &self.picked
    }

    /// Sorted list of target indices (the picked set, falling back to the active slot).
    pub fn targets(&self) -> Vec<usize> {
        if self.picked.is_empty() {
            if self.items.is_empty() {
                Vec::new()
            } else {
                vec![self.selected]
            }
        } else {
            self.picked.iter().copied().collect()
        }
    }

    /// Entry focus handle for `RegionId::Slots`: the active slot, else the first slot.
    pub fn entry_focus(&self) -> Option<FocusHandle> {
        self.handles
            .get(self.selected)
            .or_else(|| self.handles.first())
            .cloned()
    }

    /// Focus handle for slot `index`.
    pub fn slot_focus(&self, index: usize) -> Option<&FocusHandle> {
        self.handles.get(index)
    }

    /// Pending swap source index after picking `"Swap with…"`.
    pub fn swap_from(&self) -> Option<usize> {
        self.swap_from
    }

    /// Currently dragged source slot index, if any.
    pub fn held_slot(&self) -> Option<usize> {
        self.held
    }

    /// Current hovered drop target and live mode chip (`"Move"`, `"Swap"`, or `"Copy"`).
    pub fn drop_target(&self) -> Option<(usize, String)> {
        self.drop_mode.borrow().clone()
    }

    /// Whether empty slot `index` currently renders `"+ New"`.
    pub fn shows_new(&self, index: usize) -> bool {
        let Some(item) = self.items.get(index) else {
            return false;
        };
        if !item.empty {
            return false;
        }
        let first_empty = self.items.iter().find(|it| it.empty).map(|it| it.index);
        first_empty == Some(index) || self.hovered == Some(index) || self.focused == Some(index)
    }

    /// Tooltip / accessible description for slot `index`.
    pub fn slot_tooltip(&self, index: usize) -> Option<String> {
        let item = self.items.get(index)?;
        let mut parts = Vec::new();
        if !item.title.is_empty() {
            parts.push(item.title.clone());
        } else if item.empty {
            parts.push("Empty slot".into());
        }
        if item.changed {
            parts.push("Changed since comparison point".into());
        }
        if item.disabled {
            parts.push("Disabled".into());
        }
        Some(parts.join(" · "))
    }

    /// Returns true while a slot drop target is currently armed/advertised for this family.
    pub fn drop_armed(&self) -> bool {
        !self.draft_blocked
    }

    /// Computes menu items and availability reasons from `vile_app_core::slot_menu`.
    pub fn menu_items(&self) -> Vec<SlotMenuItem> {
        let cells: Vec<SlotCell> = self
            .items
            .iter()
            .map(|it| SlotCell {
                index: it.index,
                set: !it.empty,
                enabled: matches!(self.kind, SlotKind::KeyOverride | SlotKind::AltRepeat)
                    .then_some(!it.disabled),
            })
            .collect();
        slot_menu(&SlotMenuContext {
            kind: self.kind,
            targets: self.targets(),
            cells,
            clipboard: self.clipboard.clone(),
            draft: self.draft_blocked,
            platform: self.platform,
        })
    }

    /// Selects every slot in the list.
    pub fn select_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.items.is_empty() {
            return;
        }
        if self.draft_blocked {
            (self.hooks.on_blocked)(
                "Apply or revert the macro draft before selecting all slots.",
                window,
                cx,
            );
            return;
        }
        self.picked = (0..self.items.len()).collect();
        self.anchor = Some(0);
        cx.notify();
    }

    /// Handles a click on slot `index`.
    pub fn click_slot(
        &mut self,
        index: usize,
        shift: bool,
        cmd_or_ctrl: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if index >= self.items.len() {
            return;
        }
        if let Some(handle) = self.handles.get(index) {
            window.focus(handle, cx);
        }
        self.focused = Some(index);

        if let Some(from) = self.swap_from.take() {
            if self.draft_blocked {
                (self.hooks.on_blocked)(
                    "Apply or revert the macro draft before swapping slots.",
                    window,
                    cx,
                );
                cx.notify();
                return;
            }
            if from != index {
                (self.hooks.on_swap)(from, index, window, cx);
            }
            self.selected = index;
            self.picked.clear();
            self.picked.insert(index);
            self.anchor = Some(index);
            self.sync_tab_stops();
            cx.notify();
            return;
        }

        if shift {
            if self.draft_blocked {
                (self.hooks.on_blocked)(
                    "Apply or revert the macro draft before selecting slots.",
                    window,
                    cx,
                );
                return;
            }
            let anchor = self.anchor.unwrap_or(self.selected);
            self.anchor = Some(anchor);
            self.picked = (anchor.min(index)..=anchor.max(index)).collect();
            self.selected = index;
            self.sync_tab_stops();
            (self.hooks.on_select)(index, false, window, cx);
            cx.notify();
            return;
        }

        if cmd_or_ctrl {
            if self.draft_blocked {
                (self.hooks.on_blocked)(
                    "Apply or revert the macro draft before selecting slots.",
                    window,
                    cx,
                );
                return;
            }
            if self.picked.is_empty() {
                self.picked.insert(self.selected);
            }
            if self.picked.contains(&index) {
                if self.picked.len() > 1 {
                    self.picked.remove(&index);
                }
            } else {
                self.picked.insert(index);
            }
            self.anchor = Some(index);
            self.selected = index;
            self.sync_tab_stops();
            (self.hooks.on_select)(index, false, window, cx);
            cx.notify();
            return;
        }

        let creating_new = self.items[index].empty;
        self.selected = index;
        self.picked.clear();
        self.picked.insert(index);
        self.anchor = Some(index);
        self.sync_tab_stops();
        (self.hooks.on_select)(index, creating_new, window, cx);
        cx.notify();
    }

    /// Cancels an active swap selection or drag highlight.
    pub fn cancel_swap_or_drag(&mut self, cx: &mut Context<Self>) -> bool {
        let changed = self.swap_from.take().is_some() || self.held.is_some();
        self.clear_drag_state();
        if changed {
            cx.notify();
        }
        changed
    }

    /// Opens the slot context menu at `at` (defaults to slot bounds if `None`), ensuring
    /// right-clicked unselected slots become the active target first.
    pub fn open_context_menu(
        &mut self,
        index: usize,
        at: Option<Point<Pixels>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if index >= self.items.len() {
            return;
        }
        if !self.picked.contains(&index) {
            self.selected = index;
            self.picked.clear();
            self.picked.insert(index);
            self.anchor = Some(index);
            self.sync_tab_stops();
        }
        let anchor_pos = at.unwrap_or_else(|| {
            self.bounds
                .borrow()
                .get(index)
                .map(|b| b.bottom_left())
                .unwrap_or(point(px(24.), px(24.)))
        });
        let menu = self.build_context_menu(index, cx);
        let fallback = self.handles.get(index).unwrap_or(&self.root_focus);
        (self.hooks.open_menu)(anchor_pos, menu, fallback, window, cx);
        cx.notify();
    }

    /// Starts dragging slot `from` (used by GPUI drag start and unit tests).
    pub fn start_drag(&mut self, from: usize, cx: &mut Context<Self>) -> Option<SlotDrag> {
        let item = self.items.get(from)?;
        if item.empty || self.draft_blocked {
            return None;
        }
        self.held = Some(from);
        let title = if item.title.is_empty() {
            format!("Slot {from}")
        } else {
            item.title.clone()
        };
        let mode = if self.alt_held.get() { "Copy" } else { "Swap" };
        let drag = SlotDrag {
            kind: self.kind.id(),
            from,
            title,
            mode_chip: Rc::new(RefCell::new(mode.into())),
        };
        cx.notify();
        Some(drag)
    }

    /// Updates drag feedback when `drag` hovers over slot `target_index`.
    pub fn update_drag_over(
        &mut self,
        drag: &SlotDrag,
        target_index: usize,
        alt: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.draft_blocked || drag.kind != self.kind.id() || drag.from == target_index {
            return false;
        }
        let Some(target) = self.items.get(target_index) else {
            return false;
        };
        self.alt_held.set(alt);
        let mode = if alt {
            "Copy"
        } else if target.empty {
            "Move"
        } else {
            "Swap"
        };
        *drag.mode_chip.borrow_mut() = mode.into();
        self.held = Some(drag.from);
        self.drop_over = Some(target_index);
        *self.drop_mode.borrow_mut() = Some((target_index, mode.into()));
        cx.notify();
        true
    }

    /// Resolves a drop of `drag` onto `target_index`.
    pub fn perform_drop(
        &mut self,
        drag: &SlotDrag,
        target_index: usize,
        alt: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let valid = !self.draft_blocked && drag.kind == self.kind.id() && drag.from != target_index;
        let from = drag.from;
        self.clear_drag_state();
        if !valid {
            if self.draft_blocked {
                (self.hooks.on_blocked)(
                    "Apply or revert the macro draft before editing slots.",
                    window,
                    cx,
                );
            }
            cx.notify();
            return false;
        }
        if alt {
            (self.hooks.on_copy_to)(vec![from], vec![target_index], window, cx);
        } else {
            (self.hooks.on_swap)(from, target_index, window, cx);
        }
        self.selected = target_index;
        self.picked.clear();
        self.picked.insert(target_index);
        self.anchor = Some(target_index);
        self.sync_tab_stops();
        cx.notify();
        true
    }

    /// Clears transient drag/drop indicators (on cancel, drop, or blur).
    pub fn clear_drag_state(&mut self) {
        self.held = None;
        self.drop_over = None;
        self.drop_mode.borrow_mut().take();
    }

    fn sync_tab_stops(&self) {
        let active = self.selected.min(self.handles.len().saturating_sub(1));
        for (i, h) in self.handles.iter().enumerate() {
            let _ = h.clone().tab_stop(i == active);
        }
    }

    fn build_context_menu(&self, context_index: usize, cx: &Context<Self>) -> ContextMenu {
        let items = self.menu_items();
        let targets = self.targets();
        let entity = cx.entity().downgrade();
        let muted = cx.theme().colors.text_muted;
        let mut menu = ContextMenu::new();
        for entry in items {
            if entry.divider {
                menu = menu.separator();
            }
            let id = entry.id;
            let targets = targets.clone();
            let entity = entity.clone();
            let mut mi = MenuItem::new(entry.label.clone(), move |window, cx| {
                if id == SlotMenuId::Swap {
                    entity
                        .update(cx, |this, cx| {
                            this.swap_from = Some(context_index);
                            cx.notify();
                        })
                        .ok();
                } else {
                    entity
                        .update(cx, |this, cx| {
                            (this.hooks.on_action)(id, targets.clone(), window, cx);
                        })
                        .ok();
                }
            });
            if !entry.shortcut.is_empty() {
                let sc = entry.shortcut.clone();
                mi = mi.hint(move || div().text_color(muted).child(sc.clone()).into_any_element());
            }
            if !entry.reason.is_empty() {
                mi = mi.disabled(entry.reason);
            }
            menu = menu.item(mi);
        }
        menu
    }

    fn move_arrow(&self, cur: usize, key: &str) -> Option<usize> {
        let count = self.items.len();
        if count == 0 || cur >= count {
            return None;
        }
        let rows = count.div_ceil(2);
        let col_start = if cur < rows { 0 } else { rows };
        let col_end = if cur < rows { rows } else { count };
        match key {
            "up" => (cur > col_start).then_some(cur - 1),
            "down" => (cur + 1 < col_end).then_some(cur + 1),
            "right" => {
                if cur < rows && rows < count {
                    Some((cur + rows).min(count - 1))
                } else {
                    None
                }
            }
            "left" => (cur >= rows).then_some(cur - rows),
            "home" => Some(0),
            "end" => count.checked_sub(1),
            _ => None,
        }
    }

    fn handle_key_down(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(cur) = self.handles.iter().position(|h| h.is_focused(window)) else {
            return;
        };
        let key = e.keystroke.key.as_str();
        let mods = e.keystroke.modifiers;
        let cmd = mods.platform || mods.control;

        if key == "escape" && self.cancel_swap_or_drag(cx) {
            cx.stop_propagation();
            return;
        }

        if let Some(next) = self.move_arrow(cur, key)
            && !cmd
            && !mods.alt
        {
            cx.stop_propagation();
            if mods.shift {
                if self.draft_blocked {
                    (self.hooks.on_blocked)(
                        "Apply or revert the macro draft before selecting slots.",
                        window,
                        cx,
                    );
                    return;
                }
                let anchor = self.anchor.unwrap_or(self.selected);
                self.anchor = Some(anchor);
                self.picked = (anchor.min(next)..=anchor.max(next)).collect();
            } else {
                self.picked.clear();
                self.picked.insert(next);
                self.anchor = Some(next);
            }
            self.selected = next;
            self.focused = Some(next);
            if let Some(h) = self.handles.get(next) {
                window.focus(h, cx);
            }
            self.sync_tab_stops();
            (self.hooks.on_select)(next, false, window, cx);
            cx.notify();
            return;
        }

        if key == "enter" && mods.alt && !cmd {
            cx.stop_propagation();
            self.open_context_menu(cur, None, window, cx);
            return;
        }

        if key == "enter" && !cmd && !mods.alt && !mods.shift {
            cx.stop_propagation();
            if self.items.get(cur).is_some_and(|it| !it.empty) {
                (self.hooks.on_enter)(cur, window, cx);
            } else {
                (self.hooks.on_select)(cur, true, window, cx);
            }
            return;
        }

        if (key == "delete" || key == "backspace") && !cmd && !mods.alt {
            cx.stop_propagation();
            self.run_menu_shortcut(SlotMenuId::Clear, window, cx);
            return;
        }

        if cmd && !mods.alt {
            match key {
                "a" => {
                    cx.stop_propagation();
                    self.select_all(window, cx);
                }
                "c" => {
                    cx.stop_propagation();
                    self.run_menu_shortcut(SlotMenuId::Copy, window, cx);
                }
                "x" => {
                    cx.stop_propagation();
                    self.run_menu_shortcut(SlotMenuId::Cut, window, cx);
                }
                "v" => {
                    cx.stop_propagation();
                    self.run_menu_shortcut(SlotMenuId::Paste, window, cx);
                }
                "d" => {
                    cx.stop_propagation();
                    self.run_menu_shortcut(SlotMenuId::Duplicate, window, cx);
                }
                _ => {}
            }
        }
    }

    fn run_menu_shortcut(&mut self, id: SlotMenuId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(item) = self.menu_items().into_iter().find(|it| it.id == id) else {
            return;
        };
        if item.reason.is_empty() {
            let targets = self.targets();
            (self.hooks.on_action)(id, targets, window, cx);
        } else if id == SlotMenuId::Paste {
            (self.hooks.on_reason)(&item.reason, window, cx);
        } else if self.draft_blocked {
            (self.hooks.on_blocked)(
                "Apply or revert the macro draft before editing slots.",
                window,
                cx,
            );
        }
    }

    fn render_cell(&self, item: &SlotItem, show_new: bool, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let (c, m) = (&theme.colors, &theme.metrics);
        let index = item.index;
        let active = self.selected == index;
        let picked = self.picked.contains(&index);
        let is_swap_source = self.swap_from == Some(index);
        let is_held = self.held == Some(index);
        let is_drop = self.drop_over == Some(index);
        let handle = self.handles[index].clone();
        let focus_ring = c.focus_ring;
        let hover_bg = if picked && self.picked.len() > 1 {
            c.selection.alpha(0.85)
        } else if !item.empty {
            c.selection.alpha(0.75)
        } else {
            gpui::transparent_black()
        };
        let bg = if picked && self.picked.len() > 1 {
            c.selection.alpha(0.8)
        } else if !item.empty {
            c.selection.alpha(0.55)
        } else {
            gpui::transparent_black()
        };
        let has_outline = is_drop || is_swap_source || active || picked;
        let border_col = if has_outline {
            c.accent
        } else {
            gpui::transparent_black()
        };
        let subtle_border = c.border;

        let label_text: SharedString = if !item.title.is_empty() {
            item.title.clone().into()
        } else if show_new {
            "+ New".into()
        } else {
            "".into()
        };
        let tooltip = self.slot_tooltip(index).unwrap_or_default();
        let entity = cx.entity().downgrade();
        let bounds_ref = self.bounds.clone();
        let probe = canvas(
            move |b, _, _| {
                if let Some(slot) = bounds_ref.borrow_mut().get_mut(index) {
                    *slot = b;
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full();

        let summary_el = if self.kind == SlotKind::Macro && !item.empty && !item.title.is_empty() {
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .child(
                    div()
                        .max_w_full()
                        .truncate()
                        .px(px(6.))
                        .rounded(px(4.))
                        .bg(c.key_macro)
                        .text_size(px(10.5))
                        .line_height(px(17.))
                        .text_color(c.text)
                        .child(label_text),
                )
        } else {
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(11.))
                .text_color(if item.empty || item.disabled {
                    c.text_muted
                } else {
                    c.text
                })
                .child(label_text)
        };

        let kind_id = self.kind.id();
        let mut cell = div()
            .id(("slot-cell", index))
            .debug_selector(move || format!("slot-{kind_id}-{index}"))
            .role(Role::Button)
            .aria_selected(active || picked)
            .aria_label(if !item.title.is_empty() {
                format!("{index}: {}", item.title)
            } else {
                format!("{index}: Empty slot")
            })
            .track_focus(&handle)
            .relative()
            .flex()
            .flex_row()
            .items_center()
            .gap(m.space_2)
            .min_h(px(28.))
            .px(m.space_2)
            .py(m.space_1)
            .rounded(px(6.))
            .when(has_outline, |d| d.border_2())
            .when(!has_outline, |d| d.border_1())
            .border_color(border_col)
            .bg(bg)
            .when(is_held, |d| d.opacity(0.45))
            .cursor_pointer()
            .hover(move |s| {
                let st = s.bg(hover_bg);
                if item.empty && !has_outline {
                    st.border_color(subtle_border)
                } else {
                    st
                }
            })
            .focus_visible(move |s| s.border_color(focus_ring))
            .tooltip(Tooltip::text(tooltip))
            .child(probe)
            .child(
                div()
                    .min_w(px(14.))
                    .flex_none()
                    .text_size(px(12.))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(if item.empty {
                        c.text_muted.alpha(0.5)
                    } else {
                        c.text
                    })
                    .child(format!("{index}")),
            )
            .child(summary_el)
            .when(item.disabled, |d| {
                d.child(
                    div()
                        .text_size(m.font_size_xxs)
                        .text_color(c.text_muted)
                        .child("Off"),
                )
            })
            .when(item.changed, |d| {
                d.child(
                    changed_dot(c.warning, 4.)
                        .absolute()
                        .top(px(4.))
                        .right(px(4.)),
                )
            })
            .on_hover(cx.listener(move |this, entered: &bool, _, cx| {
                let next = if *entered {
                    Some(index)
                } else if this.hovered == Some(index) {
                    None
                } else {
                    return;
                };
                if this.hovered != next {
                    this.hovered = next;
                    cx.notify();
                }
            }))
            .on_click(cx.listener(move |this, e: &gpui::ClickEvent, window, cx| {
                cx.stop_propagation();
                let mods = e.modifiers();
                this.click_slot(index, mods.shift, mods.platform || mods.control, window, cx);
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    this.open_context_menu(index, Some(e.position), window, cx);
                }),
            );

        if !item.empty && !self.draft_blocked {
            let chip = Rc::new(RefCell::new(
                if self.alt_held.get() { "Copy" } else { "Swap" }.into(),
            ));
            let drag = SlotDrag {
                kind: self.kind.id(),
                from: index,
                title: if item.title.is_empty() {
                    format!("Slot {index}")
                } else {
                    item.title.clone()
                },
                mode_chip: chip.clone(),
            };
            cell = cell.draggable(
                drag,
                |d| SlotGhost(d.clone()).into_any_element(),
                move |mode| {
                    if mode == DragMode::Copy {
                        "Copy".into()
                    } else {
                        SharedString::from(chip.borrow().clone())
                    }
                },
            );
        }

        if !self.draft_blocked {
            let drag_ring = c.accent;
            let drop_entity = entity;
            let same_kind = self.kind.id();
            cell = cell
                .on_drag_move::<SlotDrag>(cx.listener(
                    move |this, ev: &gpui::DragMoveEvent<SlotDrag>, window, cx| {
                        let drag = ev.drag(cx).clone();
                        let alt = window.modifiers().alt;
                        this.update_drag_over(&drag, index, alt, cx);
                    },
                ))
                .drop_target::<SlotDrag>(
                    move |d| d.kind == same_kind && d.from != index,
                    move |drag, mode, window, cx| {
                        drop_entity
                            .update(cx, |this, cx| {
                                this.perform_drop(drag, index, mode == DragMode::Copy, window, cx);
                            })
                            .ok();
                    },
                    gpui::StyleRefinement::default()
                        .border_2()
                        .border_color(drag_ring),
                );
        }

        cell.into_any_element()
    }
}

impl Render for FeatureSlotList {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now_focused = self.handles.iter().position(|h| h.is_focused(window));
        if now_focused != self.focused {
            self.focused = now_focused;
            if now_focused.is_none() && self.held.is_some() {
                self.clear_drag_state();
            }
        }
        self.sync_tab_stops();

        let theme = cx.theme().clone();
        let (c, m) = (theme.colors, theme.metrics);
        let count = self.items.len();
        let rows = count.div_ceil(2);
        let mut left_col = div().flex_1().min_w_0().flex().flex_col().gap(m.space_2);
        let mut right_col = div().flex_1().min_w_0().flex().flex_col().gap(m.space_2);
        for (ix, item) in self.items.iter().enumerate() {
            let show_new = self.shows_new(ix);
            let cell = self.render_cell(item, show_new, cx);
            if ix < rows {
                left_col = left_col.child(cell);
            } else {
                right_col = right_col.child(cell);
            }
        }

        div()
            .id("feature-slot-list")
            .role(Role::ListBox)
            .aria_label(format!("{} slots", self.kind.id()))
            .track_focus(&self.root_focus)
            .flex()
            .flex_row()
            .items_start()
            .gap(m.space_2)
            .p(m.space_2)
            .rounded(px(10.))
            .border_1()
            .border_color(c.border)
            .bg(c.surface_sunken)
            .on_modifiers_changed(cx.listener(|this, e: &ModifiersChangedEvent, _, _| {
                this.alt_held.set(e.modifiers.alt);
            }))
            .on_key_down(cx.listener(Self::handle_key_down))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.cancel_swap_or_drag(cx);
                }),
            )
            .child(left_col)
            .child(right_col)
    }
}

#[derive(IntoElement)]
struct SlotGhost(SlotDrag);

impl RenderOnce for SlotGhost {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let (c, m) = (&theme.colors, &theme.metrics);
        div()
            .px(m.space_3)
            .py(m.space_1)
            .rounded(m.radius_control)
            .border_1()
            .border_color(c.accent)
            .bg(c.surface_raised)
            .text_size(m.font_size_sm)
            .text_color(c.text)
            .shadow_lg()
            .child(format!("{}: {}", self.0.from, self.0.title))
    }
}
