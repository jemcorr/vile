//! Feature slot list with selection, keyboard navigation, context menu, and
//! drag-and-drop (`FeatureSlotList.svelte`).

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui::{
    AnyElement, App, Bounds, BoxShadow, Context, FocusHandle, InteractiveElement, IntoElement,
    KeyDownEvent, ModifiersChangedEvent, MouseButton, MouseDownEvent, ParentElement, Pixels, Point,
    Render, Role, ScrollHandle, SharedString, StatefulInteractiveElement, Styled, Window, canvas,
    div, fill, point, prelude::*, px, size,
};
use vile_app_core::registry::Platform;
use vile_app_core::slot_menu::{SlotCell, SlotMenuContext, SlotMenuId, SlotMenuItem, slot_menu};
use vile_app_core::slots::SlotKind;
use vile_session::dto::ClipboardDto;
use vile_ui::dnd::{DragMode, DragPayload, DraggableExt, DropTargetExt};
use vile_ui::list::GUTTER;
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

/// Column-major feature slot list (`FeatureSlotList.svelte`).
pub struct FeatureSlotList {
    kind: SlotKind,
    platform: Platform,
    items: Vec<SlotItem>,
    selected: usize,
    picked: Vec<usize>,
    anchor: Option<usize>,
    swap_from: Option<usize>,
    hovered: Option<usize>,
    focused: Option<usize>,
    held: Option<SlotDrag>,
    drop_mode: Option<(usize, String)>,
    drag_release: Option<gpui::Subscription>,
    alt_held: bool,
    clipboard: Option<ClipboardDto>,
    draft_blocked: bool,
    handles: Vec<FocusHandle>,
    bounds: Rc<RefCell<Vec<Bounds<Pixels>>>>,
    scroll: ScrollHandle,
    layout_offset: Rc<Cell<Point<Pixels>>>,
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
            picked: Vec::new(),
            anchor: None,
            swap_from: None,
            hovered: None,
            focused: None,
            held: None,
            drop_mode: None,
            drag_release: None,
            alt_held: false,
            clipboard: None,
            draft_blocked: false,
            handles: Vec::new(),
            bounds: Rc::new(RefCell::new(Vec::new())),
            scroll: ScrollHandle::new(),
            layout_offset: Rc::new(Cell::new(Point::default())),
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
            if clamped != self.selected {
                self.selected = clamped;
                self.picked.clear();
                self.anchor = None;
            } else {
                self.picked.retain(|i| *i < len);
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
        self.anchor = Some(clamped);
        self.sync_tab_stops();
        cx.notify();
    }

    /// Clears selection and transient interactions when the document changes.
    pub(super) fn reset_selection(&mut self, cx: &mut Context<Self>) {
        self.selected = 0;
        self.picked.clear();
        self.anchor = None;
        self.swap_from = None;
        self.hovered = None;
        self.focused = None;
        self.clear_drag_state();
        self.sync_tab_stops();
        cx.notify();
    }

    /// Active slot index.
    pub fn selected(&self) -> usize {
        self.selected
    }

    /// Explicitly picked indices in selection order.
    pub fn picked(&self) -> &[usize] {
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
            let mut targets = self.picked.clone();
            targets.sort_unstable();
            targets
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
        self.held.as_ref().map(|drag| drag.from)
    }

    /// Current hovered drop target and live mode chip (`"Move"`, `"Swap"`, or `"Copy"`).
    pub fn drop_target(&self) -> Option<(usize, String)> {
        self.drop_mode.clone()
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
        first_empty == Some(index)
            || self.selected == index
            || self.hovered == Some(index)
            || self.focused == Some(index)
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
        if item.disabled && !item.empty {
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
        if let Some(from) = self.swap_from.take() {
            if from != index {
                if self.draft_blocked {
                    (self.hooks.on_blocked)(
                        "Apply or revert the macro draft before swapping slots.",
                        window,
                        cx,
                    );
                } else {
                    (self.hooks.on_swap)(from, index, window, cx);
                }
            }
            cx.notify();
            return;
        }

        if self.block_selection(window, cx) {
            return;
        }
        window.focus(&self.handles[index], cx);
        self.focused = Some(index);

        if shift || cmd_or_ctrl {
            if self.picked.is_empty() {
                self.picked.push(self.selected);
            }
            if let Some(position) = self.picked.iter().position(|&picked| picked == index) {
                self.picked.remove(position);
                if self.selected == index
                    && let Some(&last) = self.picked.last()
                {
                    self.select(last, false, window, cx);
                }
            } else {
                self.picked.push(index);
                self.anchor = Some(index);
                self.select(index, false, window, cx);
            }
        } else {
            self.picked.clear();
            self.anchor = Some(index);
            self.select(index, self.items[index].empty, window, cx);
        }
        cx.notify();
    }

    fn block_selection(&self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.draft_blocked {
            (self.hooks.on_blocked)(
                "Apply or revert the macro draft before selecting slots.",
                window,
                cx,
            );
        }
        self.draft_blocked
    }

    fn select(
        &mut self,
        index: usize,
        creating_new: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.selected = index;
        self.sync_tab_stops();
        (self.hooks.on_select)(index, creating_new, window, cx);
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
        let targeted = if self.picked.is_empty() {
            index == self.selected
        } else {
            self.picked.contains(&index)
        };
        if !targeted {
            if self.block_selection(window, cx) {
                return;
            }
            self.picked.clear();
            self.anchor = Some(index);
            self.select(index, false, window, cx);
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
        let drag = self.drag_for(item);
        self.held = Some(drag.clone());
        cx.notify();
        Some(drag)
    }

    fn drag_for(&self, item: &SlotItem) -> SlotDrag {
        let (family, prefix) = match self.kind {
            SlotKind::Combo => ("Combo", "C"),
            SlotKind::Macro => ("Macro", "M"),
            SlotKind::TapDance => ("Tap dance", "TD"),
            SlotKind::KeyOverride => ("Key override", "KO"),
            SlotKind::AltRepeat => ("Alternate repeat", "AR"),
        };
        let title = if item.title.is_empty() {
            "Empty"
        } else {
            &item.title
        };
        let title = format!(
            "{family} {prefix}{} · {}",
            item.index,
            title.replace('\n', " ")
        );
        let mode = if self.alt_held { "Copy" } else { "Swap" };
        SlotDrag {
            kind: self.kind.id(),
            from: item.index,
            title,
            mode_chip: Rc::new(RefCell::new(mode.into())),
        }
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
        if self.items.get(target_index).is_none() {
            return false;
        }
        self.set_drag_target(drag, Some(target_index), alt, cx);
        true
    }

    fn set_drag_target(
        &mut self,
        drag: &SlotDrag,
        target: Option<usize>,
        alt: bool,
        cx: &mut Context<Self>,
    ) {
        self.alt_held = alt;
        let mode = if alt {
            "Copy"
        } else if target.is_some_and(|index| self.items[index].empty) {
            "Move"
        } else {
            "Swap"
        };
        *drag.mode_chip.borrow_mut() = mode.into();
        let next = target.map(|index| (index, mode.into()));
        if self.held_slot() != Some(drag.from) || self.drop_mode != next {
            self.held = Some(drag.clone());
            self.drop_mode = next;
            cx.notify();
        }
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
        cx.notify();
        true
    }

    /// Clears transient drag/drop indicators when the drag ends.
    pub fn clear_drag_state(&mut self) {
        self.held = None;
        self.drop_mode = None;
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

    fn rows_per_column(&self) -> usize {
        if self.kind == SlotKind::Macro { 8 } else { 16 }
    }

    fn move_arrow(&self, key: &str) -> Option<usize> {
        let count = self.items.len();
        let cur = self.selected;
        if cur >= count {
            return None;
        }
        let rows = self.rows_per_column();
        let row = cur % rows;
        match key {
            "up" => (row > 0).then(|| cur - 1),
            "down" => (row + 1 < rows && cur + 1 < count).then_some(cur + 1),
            "right" => (cur + rows < count).then_some(cur + rows),
            "left" => (cur >= rows).then(|| cur - rows),
            _ => None,
        }
    }

    fn reveal_slot(&self, index: usize) {
        let mut bounds = self.bounds.borrow()[index];
        let viewport = self.scroll.bounds();
        if bounds.size.width <= px(0.) || viewport.size.height <= px(0.) {
            return;
        }
        let offset = self.scroll.offset();
        // Multiple key events can update the scroll offset before the next layout.
        bounds.origin += offset - self.layout_offset.get();
        let adjust = |start: Pixels, end: Pixels, min: Pixels, max: Pixels| {
            if start < min {
                min - start
            } else if end > max {
                max - end
            } else {
                px(0.)
            }
        };
        let x = offset.x
            + adjust(
                bounds.left(),
                bounds.right(),
                viewport.left(),
                viewport.right(),
            );
        let y = offset.y
            + adjust(
                bounds.top(),
                bounds.bottom(),
                viewport.top(),
                viewport.bottom(),
            );
        let max = self.scroll.max_offset();
        self.scroll
            .set_offset(point(x.clamp(-max.x, px(0.)), y.clamp(-max.y, px(0.))));
    }

    fn handle_key_down(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(cur) = self.handles.iter().position(|h| h.is_focused(window)) else {
            return;
        };
        let key = e.keystroke.key.as_str();
        let mods = e.keystroke.modifiers;
        let cmd = mods.platform || mods.control;

        if mods.function {
            return;
        }

        if key == "escape" && self.cancel_swap_or_drag(cx) {
            cx.stop_propagation();
            return;
        }

        if !cmd
            && !mods.alt
            && let Some(next) = self.move_arrow(key)
        {
            cx.stop_propagation();
            if self.block_selection(window, cx) {
                return;
            }
            if mods.shift {
                let anchor = self.anchor.unwrap_or(self.selected);
                self.anchor = Some(anchor);
                self.picked = (anchor.min(next)..=anchor.max(next)).collect();
            } else {
                self.picked.clear();
                self.anchor = Some(next);
            }
            self.focused = Some(next);
            self.reveal_slot(next);
            window.focus(&self.handles[next], cx);
            self.select(next, false, window, cx);
            cx.notify();
            return;
        }

        if key == "contextmenu" || (key == "enter" && mods.alt && !cmd && !mods.shift) {
            cx.stop_propagation();
            self.open_context_menu(cur, None, window, cx);
            return;
        }

        if key == "enter"
            && !mods.modified()
            && self.swap_from.is_none()
            && cur == self.selected
            && self.items.get(cur).is_some_and(|it| !it.empty)
        {
            cx.stop_propagation();
            window.prevent_default();
            (self.hooks.on_enter)(cur, window, cx);
            return;
        }

        if (key == "delete" || key == "backspace") && !mods.modified() {
            cx.stop_propagation();
            self.run_menu_shortcut(SlotMenuId::Clear, window, cx);
            return;
        }

        if cmd && !mods.alt && !mods.shift {
            let primary = match self.platform {
                Platform::Mac => mods.platform && !mods.control,
                Platform::Other => mods.control && !mods.platform,
            };
            match key {
                "a" if primary => {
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
        let swap_ring = self.swap_from.is_some_and(|source| {
            source == index || self.hovered == Some(index) || self.focused == Some(index)
        });
        let show_ring = active || self.focused == Some(index) || swap_ring;
        let is_held = self.held_slot() == Some(index);
        let drop = self
            .drop_mode
            .as_ref()
            .filter(|(target, _)| *target == index);
        let drop_tint = drop.map(|(_, mode)| {
            if mode == "Copy" {
                (
                    c.changed_marker,
                    c.background.blend(c.changed_marker.alpha(0.28)),
                )
            } else {
                (c.accent, c.background.blend(c.selection.alpha(0.7)))
            }
        });
        let handle = self.handles[index].clone();
        let accent = c.accent;
        let transparent = gpui::transparent_black();
        let hover_bg = if let Some((_, fill)) = drop_tint {
            fill
        } else if !item.empty {
            c.selection.alpha(0.75)
        } else {
            transparent
        };
        let bg = if let Some((_, fill)) = drop_tint {
            fill
        } else if !item.empty {
            c.selection.alpha(0.55)
        } else {
            transparent
        };
        let border_col =
            drop_tint.map_or(if picked { accent } else { transparent }, |(ring, _)| ring);
        let subtle_border = c.border;
        let empty = item.empty;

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
        let layout_offset = self.layout_offset.clone();
        let scroll = self.scroll.clone();
        let probe = canvas(
            move |b, _, _| {
                layout_offset.set(scroll.offset());
                if let Some(slot) = bounds_ref.borrow_mut().get_mut(index) {
                    *slot = b;
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset(px(-1.));

        let summary_el = if self.kind == SlotKind::Macro && !item.empty && !item.title.is_empty() {
            let chip_bg = if theme.appearance == vile_ui::theme::Appearance::Light {
                c.key_macro.blend(c.text.alpha(0.16))
            } else {
                c.key_macro
            };
            div().flex_1().min_w_0().flex().items_center().child(
                div()
                    .max_w_full()
                    .truncate()
                    .px(m.space_2)
                    .rounded(px(4.))
                    .bg(chip_bg)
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
                .line_height(px(16.))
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
            .h(px(28.))
            .flex_none()
            .px(m.space_2)
            .py(m.space_1)
            .rounded(px(6.))
            .border_1()
            .border_color(border_col)
            .bg(bg)
            .when_some(drop_tint, |d, (ring, _)| {
                d.shadow(vec![
                    BoxShadow::new(px(0.), px(0.), ring.alpha(0.45)).spread_radius(px(2.)),
                ])
            })
            .when(is_held, |d| d.opacity(0.38))
            .cursor_pointer()
            .hover(move |s| {
                let st = s.bg(hover_bg);
                if empty && !picked && drop_tint.is_none() {
                    st.border_color(subtle_border)
                } else {
                    st
                }
            })
            .tooltip(Tooltip::text(tooltip))
            .child(probe)
            .when(show_ring, |d| {
                d.child(
                    div()
                        .absolute()
                        .inset(px(-1.))
                        .rounded(px(6.))
                        .border_2()
                        .border_color(accent)
                        .when(swap_ring, |ring| ring.border_dashed()),
                )
            })
            .child(
                div()
                    .min_w(px(14.))
                    .flex_none()
                    .text_size(px(12.))
                    .line_height(px(16.))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(if item.empty {
                        c.text_muted.alpha(0.5)
                    } else {
                        c.text
                    })
                    .child(format!("{index}")),
            )
            .child(summary_el)
            .when(item.disabled && !item.empty, |d| {
                d.child(
                    div()
                        .text_size(m.font_size_xxs)
                        .text_color(c.text_muted)
                        .child("Off"),
                )
            })
            .when(item.changed, |d| {
                d.child(
                    changed_dot(c.changed_marker, 4.)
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
            let drag = self.drag_for(item);
            let chip = drag.mode_chip.clone();
            let source = entity.clone();
            cell = cell.draggable_with(
                drag.clone(),
                |d| {
                    div()
                        .min_w_0()
                        .truncate()
                        .child(d.title.clone())
                        .into_any_element()
                },
                move |mode| {
                    if mode == DragMode::Copy {
                        "Copy".into()
                    } else {
                        SharedString::from(chip.borrow().clone())
                    }
                },
                move |ghost, cx| {
                    ghost.update(cx, |ghost, _| ghost.frame_label());
                    source
                        .update(cx, |this, cx| {
                            this.held = Some(drag.clone());
                            this.drag_release = Some(cx.observe_release(ghost, |this, _, cx| {
                                this.clear_drag_state();
                                cx.notify();
                            }));
                            cx.notify();
                        })
                        .ok();
                },
            );
        }

        if !self.draft_blocked {
            let drop_entity = entity;
            let same_kind = self.kind.id();
            cell = cell.drop_target::<SlotDrag>(
                move |d| d.kind == same_kind && d.from != index,
                move |drag, mode, window, cx| {
                    drop_entity
                        .update(cx, |this, cx| {
                            this.perform_drop(drag, index, mode == DragMode::Copy, window, cx);
                        })
                        .ok();
                },
                gpui::StyleRefinement::default(),
            );
        }

        cell.into_any_element()
    }
}

impl Render for FeatureSlotList {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now_focused = self.handles[..self.items.len()]
            .iter()
            .position(|h| h.is_focused(window));
        if now_focused != self.focused {
            self.focused = now_focused;
            if let Some(index) = now_focused {
                self.reveal_slot(index);
            }
        }
        self.sync_tab_stops();

        let theme = cx.theme().clone();
        let (c, m) = (theme.colors, theme.metrics);
        let rows = self.rows_per_column();
        let multiple_columns = self.items.len() > rows;
        let viewport = div()
            .id("feature-slot-viewport")
            .debug_selector(|| "feature-slot-viewport".into())
            .size_full()
            .min_h_0()
            .flex()
            .items_start()
            .gap(m.space_2)
            .overflow_y_scroll()
            .when(multiple_columns, |d| d.overflow_x_scroll())
            .track_scroll(&self.scroll)
            .children(self.items.chunks(rows).map(|column| {
                div()
                    .flex_1()
                    .min_w(px(120.))
                    .flex()
                    .flex_col()
                    .gap(m.space_2)
                    .children(
                        column
                            .iter()
                            .map(|item| self.render_cell(item, self.shows_new(item.index), cx)),
                    )
            }));

        let scroll = self.scroll.clone();
        let scrollbar = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let max = scroll.max_offset().y;
                let height = bounds.size.height;
                if max > px(0.) && height > px(0.) {
                    let thumb = (height * (height / (height + max))).clamp(px(0.), height);
                    let top = (height - thumb) * (scroll.offset().y.abs() / max).clamp(0., 1.);
                    let thumb_bounds = Bounds::new(
                        point(bounds.left() + px(2.), bounds.top() + top),
                        size(GUTTER - px(4.), thumb),
                    );
                    window.paint_quad(fill(thumb_bounds, c.border_strong).corner_radii(px(3.)));
                }
            },
        )
        .absolute()
        .top(m.space_2)
        .bottom(m.space_2)
        .right(m.space_2)
        .w(GUTTER);

        div()
            .id("feature-slot-list")
            .role(Role::ListBox)
            .aria_label(format!("{} slots", self.kind.id()))
            .track_focus(&self.root_focus)
            .relative()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .p(m.space_2)
            .pr(m.space_2 + GUTTER)
            .rounded(px(10.))
            .border_1()
            .border_color(c.border)
            .bg(c.surface_sunken)
            .on_modifiers_changed(cx.listener(|this, e: &ModifiersChangedEvent, _, cx| {
                this.alt_held = e.modifiers.alt;
                if let Some(drag) = this.held.clone() {
                    let target = this.drop_mode.as_ref().map(|(target, _)| *target);
                    this.set_drag_target(&drag, target, e.modifiers.alt, cx);
                }
            }))
            .on_drag_move::<DragPayload<SlotDrag>>(cx.listener(
                |this, event: &gpui::DragMoveEvent<DragPayload<SlotDrag>>, window, cx| {
                    let drag = event.drag(cx).value().clone();
                    if this.draft_blocked || drag.kind != this.kind.id() {
                        return;
                    }
                    let position = event.event.position;
                    let target = this
                        .scroll
                        .bounds()
                        .contains(&position)
                        .then(|| {
                            this.bounds
                                .borrow()
                                .iter()
                                .position(|bounds| bounds.contains(&position))
                        })
                        .flatten()
                        .filter(|index| *index != drag.from);
                    this.set_drag_target(&drag, target, window.modifiers().alt, cx);
                },
            ))
            .on_key_down(cx.listener(Self::handle_key_down))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.held.is_some() {
                        this.clear_drag_state();
                        cx.notify();
                    }
                }),
            )
            .child(viewport)
            .child(scrollbar)
    }
}
