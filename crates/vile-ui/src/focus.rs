//! Keyboard focus plumbing for GPUI windows.
//!
//! Split: this module is option (a), GPUI plumbing plus callbacks. It owns
//! focus handles, the "remembered focus" per region, the roving container and
//! the focus ring style. It does not own any rule. Which region comes next,
//! and which item an arrow key selects, are decided by caller closures, so the
//! app can plug in `vile_app_core::focus` (`Regions`, `Roving1D`, `Roving2D`)
//! without `vile-ui` naming a vile type and without duplicating the rules.
//!
//! Key bindings are not set here. The app binds [`CycleRegionNext`] and
//! [`CycleRegionPrev`] itself.
//!
//! GPUI facts used (rev 322df1c): `FocusHandle::{tab_stop, contains_focused,
//! contains, downgrade}`, `Window::{focus, focused, on_focus_out}`, the
//! `focus_visible` style (applies only while the last input was a key press),
//! and `Window::focus_next/focus_prev` for tab order. `on_focus_out` of a
//! region handle reports the blurred descendant, which is the remembered one.

use std::cell::RefCell;
use std::hash::Hash;
use std::rc::Rc;

use gpui::{
    App, FocusHandle, Hsla, InteractiveElement, Keystroke, Styled, Subscription, WeakFocusHandle,
    Window, actions, transparent_black,
};

actions!(
    vile_ui_focus,
    [
        /// Move focus to the next region (the app binds the keys).
        CycleRegionNext,
        /// Move focus to the previous region (the app binds the keys).
        CycleRegionPrev
    ]
);

/// Direction of a region cycle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CycleDirection {
    /// Forward.
    Next,
    /// Backward.
    Prev,
}

struct RegionEntry<R> {
    id: R,
    handle: FocusHandle,
    remembered: Option<WeakFocusHandle>,
    _sub: Subscription,
}

/// Registry of focus regions: `R -> FocusHandle`, plus the last focused
/// descendant of each region. Cheap to clone; clones share state.
pub struct RegionHost<R> {
    inner: Rc<RefCell<Vec<RegionEntry<R>>>>,
}

impl<R> Clone for RegionHost<R> {
    fn clone(&self) -> Self {
        Self {
            inner: self.inner.clone(),
        }
    }
}

impl<R> Default for RegionHost<R> {
    fn default() -> Self {
        Self {
            inner: Rc::default(),
        }
    }
}

impl<R: Copy + Eq + Hash + 'static> RegionHost<R> {
    /// Empty registry.
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers (or replaces) a region. The region element must track
    /// `handle`. Focus leaving the region records the blurred descendant.
    pub fn register(&self, id: R, handle: &FocusHandle, window: &mut Window, cx: &mut App) {
        let weak_self = Rc::downgrade(&self.inner);
        let sub = window.on_focus_out(handle, cx, move |event, _, _| {
            if let Some(inner) = weak_self.upgrade()
                && let Some(entry) = inner.borrow_mut().iter_mut().find(|e| e.id == id)
            {
                entry.remembered = Some(event.blurred);
            }
        });
        let mut entries = self.inner.borrow_mut();
        entries.retain(|e| e.id != id);
        entries.push(RegionEntry {
            id,
            handle: handle.clone(),
            remembered: None,
            _sub: sub,
        });
    }

    /// Removes a region.
    pub fn unregister(&self, id: R) {
        self.inner.borrow_mut().retain(|e| e.id != id);
    }

    /// The region's own handle.
    pub fn handle(&self, id: R) -> Option<FocusHandle> {
        self.inner
            .borrow()
            .iter()
            .find(|e| e.id == id)
            .map(|e| e.handle.clone())
    }

    /// Sets the remembered descendant by hand.
    pub fn remember(&self, id: R, handle: &FocusHandle) {
        if let Some(e) = self.inner.borrow_mut().iter_mut().find(|e| e.id == id) {
            e.remembered = Some(handle.downgrade());
        }
    }

    /// The remembered descendant, if its handle is still alive.
    pub fn remembered(&self, id: R) -> Option<FocusHandle> {
        self.inner
            .borrow()
            .iter()
            .find(|e| e.id == id)
            .and_then(|e| e.remembered.as_ref()?.upgrade())
    }

    /// Focuses the region entry point: the remembered handle when it is alive,
    /// else `fallback`, else the region's own handle. Returns the handle focused,
    /// or `None` for an unknown region.
    pub fn focus_region(
        &self,
        id: R,
        fallback: Option<&FocusHandle>,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<FocusHandle> {
        let region = self.handle(id)?;
        let target = self
            .remembered(id)
            .filter(|h| region.contains(h, window))
            .or_else(|| fallback.cloned())
            .unwrap_or(region);
        window.focus(&target, cx);
        Some(target)
    }

    /// The first registered region that contains the focused element.
    pub fn focused_region(&self, window: &Window, cx: &App) -> Option<R> {
        self.inner
            .borrow()
            .iter()
            .find(|e| e.handle.contains_focused(window, cx))
            .map(|e| e.id)
    }

    /// Whether `id` contains the focused element.
    pub fn contains_focused(&self, id: R, window: &Window, cx: &App) -> bool {
        self.handle(id)
            .is_some_and(|h| h.contains_focused(window, cx))
    }

    /// Installs the cycle actions on `element`. `decide` gets the current
    /// region and the direction and returns the target region with an optional
    /// fallback handle (used when nothing is remembered). Returning `None`
    /// does nothing.
    pub fn on_cycle<E, F>(&self, element: E, decide: F) -> E
    where
        E: InteractiveElement,
        F: Fn(Option<R>, CycleDirection) -> Option<(R, Option<FocusHandle>)> + 'static,
    {
        let decide = Rc::new(decide);
        let run = {
            let host = self.clone();
            move |dir: CycleDirection, window: &mut Window, cx: &mut App| {
                let current = host.focused_region(window, cx);
                if let Some((target, fallback)) = decide(current, dir) {
                    host.focus_region(target, fallback.as_ref(), window, cx);
                }
            }
        };
        let next = run.clone();
        element
            .on_action(move |_: &CycleRegionNext, window, cx| {
                next(CycleDirection::Next, window, cx)
            })
            .on_action(move |_: &CycleRegionPrev, window, cx| run(CycleDirection::Prev, window, cx))
    }
}

/// A navigation key understood by a roving container.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RovingKey {
    /// Left arrow.
    Left,
    /// Right arrow.
    Right,
    /// Up arrow.
    Up,
    /// Down arrow.
    Down,
    /// Home.
    Home,
    /// End.
    End,
}

impl RovingKey {
    /// Maps a keystroke without modifiers to a roving key.
    pub fn from_keystroke(k: &Keystroke) -> Option<Self> {
        if k.modifiers.modified() {
            return None;
        }
        Some(match k.key.as_str() {
            "left" => Self::Left,
            "right" => Self::Right,
            "up" => Self::Up,
            "down" => Self::Down,
            "home" => Self::Home,
            "end" => Self::End,
            _ => return None,
        })
    }
}

struct RovingState {
    items: Vec<FocusHandle>,
    active: usize,
}

/// Roving tab stop state for a 1-D or 2-D group. Exactly one item is a tab
/// stop: the focused one, else the last active one. Cheap to clone.
#[derive(Clone)]
pub struct Roving {
    state: Rc<RefCell<RovingState>>,
}

impl Roving {
    /// New group with `items` (in order; for a grid, row-major).
    pub fn new(items: Vec<FocusHandle>) -> Self {
        let r = Self {
            state: Rc::new(RefCell::new(RovingState { items, active: 0 })),
        };
        r.apply_tab_stops();
        r
    }

    /// Replaces the items.
    pub fn set_items(&self, items: Vec<FocusHandle>) {
        self.state.borrow_mut().items = items;
        self.apply_tab_stops();
    }

    /// Number of items.
    pub fn len(&self) -> usize {
        self.state.borrow().items.len()
    }

    /// Whether the group has no items.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Focus handle of item `index`.
    pub fn item(&self, index: usize) -> Option<FocusHandle> {
        self.state.borrow().items.get(index).cloned()
    }

    /// Index of the active item (the tab stop).
    pub fn active(&self) -> usize {
        self.state.borrow().active
    }

    /// Index of the focused item, if focus is on one.
    pub fn focused_index(&self, window: &Window) -> Option<usize> {
        self.state
            .borrow()
            .items
            .iter()
            .position(|h| h.is_focused(window))
    }

    /// Makes the focused item (if any) active and sets the tab stops. Call in
    /// `render` so mouse focus changes are picked up.
    pub fn sync(&self, window: &Window) {
        if let Some(i) = self.focused_index(window) {
            self.state.borrow_mut().active = i;
        }
        self.apply_tab_stops();
    }

    /// Focuses item `index` and makes it the tab stop.
    pub fn focus_index(&self, index: usize, window: &mut Window, cx: &mut App) -> bool {
        let Some(h) = self.item(index) else {
            return false;
        };
        self.state.borrow_mut().active = index;
        self.apply_tab_stops();
        window.focus(&h, cx);
        true
    }

    fn apply_tab_stops(&self) {
        let s = self.state.borrow();
        let active = s.active.min(s.items.len().saturating_sub(1));
        for (i, h) in s.items.iter().enumerate() {
            let _ = h.clone().tab_stop(i == active);
        }
    }
}

/// Makes `element` move focus inside `roving` on arrow keys, Home and End.
/// `nav(current, key, len)` returns the new index, or `None` to ignore the key
/// (the event then propagates). The app plugs `Roving1D/2D` in here, for
/// example by mapping keys to its own direction type.
pub fn roving_keys<E, F>(element: E, roving: &Roving, nav: F) -> E
where
    E: InteractiveElement,
    F: Fn(usize, RovingKey, usize) -> Option<usize> + 'static,
{
    let roving = roving.clone();
    element.on_key_down(move |event, window, cx| {
        let Some(key) = RovingKey::from_keystroke(&event.keystroke) else {
            return;
        };
        let Some(current) = roving.focused_index(window) else {
            return;
        };
        if let Some(next) = nav(current, key, roving.len())
            && roving.focus_index(next, window, cx)
        {
            cx.stop_propagation();
        }
    })
}

/// Focus ring drawn on the control's own border (no outer offset), only for
/// keyboard focus. Gives the element a 1px transparent border at rest, then
/// colours it with `color` under `focus_visible`. Call it before any custom
/// `border_color`. The element must track a focus handle.
pub fn focus_ring<E>(element: E, color: Hsla) -> E
where
    E: Styled + InteractiveElement,
{
    element
        .border_1()
        .border_color(transparent_black())
        .focus_visible(move |s| s.border_color(color))
}
