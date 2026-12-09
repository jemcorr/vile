//! Keyboard focus state: window regions, roving tab stops and modal focus scopes.
//!
//! No DOM and no GPUI: the view layer passes plain ids, indices and opaque string keys.

/// A focus region of the window, in the fixed cycle order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RegionId {
    /// Document toolbar.
    Toolbar,
    /// Workspace tabs.
    Workspaces,
    /// Layer ribbon (Keymap workspace only).
    Ribbon,
    /// Keyboard board (Keymap workspace only).
    Board,
    /// Feature slot list (feature workspaces only).
    Slots,
    /// Feature slot form (feature workspaces only).
    Editor,
    /// Side inspector.
    Inspector,
    /// Floating picker.
    Picker,
    /// Toast with a button.
    Toast,
}

impl RegionId {
    /// Every region in cycle order.
    pub const ALL: [RegionId; 9] = [
        RegionId::Toolbar,
        RegionId::Workspaces,
        RegionId::Ribbon,
        RegionId::Board,
        RegionId::Slots,
        RegionId::Editor,
        RegionId::Inspector,
        RegionId::Picker,
        RegionId::Toast,
    ];

    /// The TS string id of the region.
    pub fn id(&self) -> &'static str {
        match self {
            RegionId::Toolbar => "toolbar",
            RegionId::Workspaces => "workspaces",
            RegionId::Ribbon => "ribbon",
            RegionId::Board => "board",
            RegionId::Slots => "slots",
            RegionId::Editor => "editor",
            RegionId::Inspector => "inspector",
            RegionId::Picker => "picker",
            RegionId::Toast => "toast",
        }
    }

    /// The main region of a workspace: slots in feature workspaces, board in Keymap.
    pub fn main(feature: bool) -> RegionId {
        if feature {
            RegionId::Slots
        } else {
            RegionId::Board
        }
    }

    /// Whether the region can exist in the given workspace kind.
    pub fn in_workspace(&self, feature: bool) -> bool {
        match self {
            RegionId::Ribbon | RegionId::Board => !feature,
            RegionId::Slots | RegionId::Editor => feature,
            _ => true,
        }
    }

    fn slot(self) -> usize {
        Self::ALL.iter().position(|r| *r == self).unwrap_or(0)
    }
}

/// Direction of a region cycle (Ctrl+Tab is `Next`, Ctrl+Shift+Tab is `Prev`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// Forward.
    Next,
    /// Backward.
    Prev,
}

impl Step {
    fn delta(self) -> isize {
        match self {
            Step::Next => 1,
            Step::Prev => -1,
        }
    }
}

/// Region cycle state: visible regions, current region and remembered focus per region.
#[derive(Clone, Debug, Default)]
pub struct Regions {
    visible: [bool; 9],
    current: Option<RegionId>,
    remembered: [Option<String>; 9],
    feature: bool,
}

impl Regions {
    /// Empty state: nothing visible, nothing focused, Keymap workspace.
    pub fn new() -> Self {
        Self::default()
    }

    /// Set which regions are visible. Replaces the previous set.
    pub fn set_visible(&mut self, visible: &[RegionId]) {
        self.visible = [false; 9];
        for r in visible {
            self.visible[r.slot()] = true;
        }
    }

    /// The visible regions in fixed cycle order.
    pub fn visible(&self) -> Vec<RegionId> {
        RegionId::ALL
            .into_iter()
            .filter(|r| self.visible[r.slot()])
            .collect()
    }

    /// Set whether a feature workspace is active. Decides the main region.
    pub fn set_feature(&mut self, feature: bool) {
        self.feature = feature;
    }

    /// The main region of the active workspace.
    pub fn main(&self) -> RegionId {
        RegionId::main(self.feature)
    }

    /// The region that holds focus, if any.
    pub fn current(&self) -> Option<RegionId> {
        self.current
    }

    /// Record that focus is in `region`.
    pub fn focus(&mut self, region: RegionId) {
        self.current = Some(region);
    }

    /// Record that focus is outside every region.
    pub fn clear_current(&mut self) {
        self.current = None;
    }

    /// Remember the focus key last used inside `region`.
    pub fn remember(&mut self, region: RegionId, key: impl Into<String>) {
        self.remembered[region.slot()] = Some(key.into());
    }

    /// Drop the remembered key of `region`.
    pub fn forget(&mut self, region: RegionId) {
        self.remembered[region.slot()] = None;
    }

    /// The remembered focus key of `region`.
    pub fn remembered(&self, region: RegionId) -> Option<&str> {
        self.remembered[region.slot()].as_deref()
    }

    /// Where focus lands when entering `region`: the remembered key when `usable` accepts it.
    /// `None` means the view picks its own default (active slot, current layer, first control).
    pub fn entry_point(&self, region: RegionId, usable: impl Fn(&str) -> bool) -> Option<&str> {
        self.remembered(region).filter(|k| usable(k))
    }

    /// Pure cycle from an explicit current region. A current region that is missing or hidden
    /// starts at the first region going forward and the last going backward.
    pub fn cycle_from(&self, current: Option<RegionId>, step: Step) -> Option<RegionId> {
        let list = self.visible();
        if list.is_empty() {
            return None;
        }
        let index = current.and_then(|c| list.iter().position(|r| *r == c));
        match index {
            None => match step {
                Step::Next => list.first().copied(),
                Step::Prev => list.last().copied(),
            },
            Some(i) => {
                let n = list.len() as isize;
                Some(list[(i as isize + step.delta()).rem_euclid(n) as usize])
            }
        }
    }

    /// Move to the next or previous visible region and make it current. Starts from the
    /// current region, or the main region when focus is outside every region.
    pub fn cycle(&mut self, step: Step) -> Option<RegionId> {
        self.cycle_skipping(step, |_| true)
    }

    /// Like [`Regions::cycle`], but regions where `can_enter` is false (nothing focusable) are
    /// skipped. Tries each visible region at most once.
    pub fn cycle_skipping(
        &mut self,
        step: Step,
        mut can_enter: impl FnMut(RegionId) -> bool,
    ) -> Option<RegionId> {
        let tries = self.visible().len();
        let mut cur = Some(self.current.unwrap_or_else(|| self.main()));
        for _ in 0..tries {
            let next = self.cycle_from(cur, step)?;
            if can_enter(next) {
                self.current = Some(next);
                return Some(next);
            }
            cur = Some(next);
        }
        None
    }

    /// True when Escape moves focus to the main region: focus is in a region other than main.
    /// Otherwise the key must pass through.
    pub fn escape_consumes(&self) -> bool {
        matches!(self.current, Some(c) if c != self.main())
    }

    /// Escape: focus the main region and return it.
    pub fn escape(&mut self) -> RegionId {
        let main = self.main();
        self.current = Some(main);
        main
    }
}

/// Navigation keys handled by roving groups.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavKey {
    /// ArrowLeft.
    Left,
    /// ArrowRight.
    Right,
    /// ArrowUp.
    Up,
    /// ArrowDown.
    Down,
    /// Home: first item.
    Home,
    /// End: last item.
    End,
}

/// Arrow axis of a 1-D roving group.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Orientation {
    /// Left and Right move.
    Horizontal,
    /// Up and Down move.
    Vertical,
}

fn enabled_items(disabled: &[bool]) -> Vec<usize> {
    (0..disabled.len()).filter(|i| !disabled[*i]).collect()
}

fn first_enabled(disabled: &[bool]) -> usize {
    enabled_items(disabled).first().copied().unwrap_or(0)
}

fn step_in(items: &[usize], index: usize, dir: isize, wrap: bool) -> Option<usize> {
    let pos = items.iter().position(|i| *i == index)? as isize;
    let n = items.len() as isize;
    let next = pos + dir;
    if (0..n).contains(&next) {
        Some(items[next as usize])
    } else if wrap {
        Some(items[next.rem_euclid(n) as usize])
    } else {
        Some(index)
    }
}

/// Roving tab stop over a 1-D list or toolbar. Disabled items are skipped.
#[derive(Clone, Debug)]
pub struct Roving1D {
    len: usize,
    index: usize,
    wrap: bool,
    orientation: Orientation,
    disabled: Vec<bool>,
}

impl Roving1D {
    /// New group with the tab stop on the first item.
    pub fn new(len: usize, orientation: Orientation, wrap: bool) -> Self {
        Self {
            len,
            index: 0,
            wrap,
            orientation,
            disabled: vec![false; len],
        }
    }

    /// Index of the item that holds the tab stop.
    pub fn index(&self) -> usize {
        self.index
    }

    /// Number of items.
    pub fn len(&self) -> usize {
        self.len
    }

    /// True when the group has no items.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Change the item count. Keeps the tab stop when it is still enabled, else the first enabled item.
    pub fn set_len(&mut self, len: usize) {
        self.len = len;
        self.disabled.resize(len, false);
        self.sync();
    }

    /// Enable or disable one item. An out-of-range index is ignored.
    pub fn set_disabled(&mut self, index: usize, disabled: bool) {
        if let Some(d) = self.disabled.get_mut(index) {
            *d = disabled;
        }
        self.sync();
    }

    /// Put the tab stop on `index` (the TS `current` option). Ignored when disabled or out of range.
    pub fn set_current(&mut self, index: usize) {
        if self.disabled.get(index) == Some(&false) {
            self.index = index;
        }
    }

    fn sync(&mut self) {
        if self.disabled.get(self.index) != Some(&false) {
            self.index = first_enabled(&self.disabled);
        }
    }

    /// Whether the group handles `key` (the TS `preventDefault` case), even if the index stays.
    pub fn consumes(&self, key: NavKey) -> bool {
        match key {
            NavKey::Home | NavKey::End => true,
            NavKey::Left | NavKey::Right => self.orientation == Orientation::Horizontal,
            NavKey::Up | NavKey::Down => self.orientation == Orientation::Vertical,
        }
    }

    /// Apply a key. Returns whether the index changed.
    pub fn handle(&mut self, key: NavKey) -> bool {
        if !self.consumes(key) {
            return false;
        }
        let items = enabled_items(&self.disabled);
        if !items.contains(&self.index) {
            return false;
        }
        let target = match key {
            NavKey::Home => items.first().copied(),
            NavKey::End => items.last().copied(),
            NavKey::Left | NavKey::Up => step_in(&items, self.index, -1, self.wrap),
            NavKey::Right | NavKey::Down => step_in(&items, self.index, 1, self.wrap),
        };
        match target {
            Some(t) if t != self.index => {
                self.index = t;
                true
            }
            _ => false,
        }
    }
}

#[derive(Clone, Debug)]
enum Layout {
    /// No geometry: Up/Down step linearly like Left/Right.
    Linear,
    /// Horizontal centre of each cell, per row, row-major.
    Rows(Vec<Vec<f32>>),
}

/// Roving tab stop over a 2-D grid. Cells are numbered row-major in a flat index.
#[derive(Clone, Debug)]
pub struct Roving2D {
    layout: Layout,
    len: usize,
    index: usize,
    wrap: bool,
    disabled: Vec<bool>,
}

impl Roving2D {
    /// Grid from the horizontal centre of every cell, one inner vec per row. Rows may differ in length.
    /// Empty rows are dropped.
    pub fn new(rows: Vec<Vec<f32>>, wrap: bool) -> Self {
        let rows: Vec<Vec<f32>> = rows.into_iter().filter(|r| !r.is_empty()).collect();
        let len = rows.iter().map(Vec::len).sum();
        Self {
            layout: Layout::Rows(rows),
            len,
            index: 0,
            wrap,
            disabled: vec![false; len],
        }
    }

    /// Grid without geometry (the TS jsdom case): Up/Down move like Left/Right.
    pub fn linear(len: usize, wrap: bool) -> Self {
        Self {
            layout: Layout::Linear,
            len,
            index: 0,
            wrap,
            disabled: vec![false; len],
        }
    }

    /// Flat index of the item that holds the tab stop.
    pub fn index(&self) -> usize {
        self.index
    }

    /// Number of cells.
    pub fn len(&self) -> usize {
        self.len
    }

    /// True when the grid has no cells.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Enable or disable one cell. An out-of-range index is ignored.
    pub fn set_disabled(&mut self, index: usize, disabled: bool) {
        if let Some(d) = self.disabled.get_mut(index) {
            *d = disabled;
        }
        if self.disabled.get(self.index) != Some(&false) {
            self.index = first_enabled(&self.disabled);
        }
    }

    /// Put the tab stop on `index`. Ignored when disabled or out of range.
    pub fn set_current(&mut self, index: usize) {
        if self.disabled.get(index) == Some(&false) {
            self.index = index;
        }
    }

    /// Row and column of the current cell. `None` in linear layout.
    pub fn position(&self) -> Option<(usize, usize)> {
        let Layout::Rows(rows) = &self.layout else {
            return None;
        };
        let mut start = 0;
        for (r, row) in rows.iter().enumerate() {
            if self.index < start + row.len() {
                return Some((r, self.index - start));
            }
            start += row.len();
        }
        None
    }

    /// Enabled cells grouped by non-empty row, with centres.
    fn enabled_rows(&self, rows: &[Vec<f32>]) -> Vec<Vec<(usize, f32)>> {
        let mut out = Vec::new();
        let mut start = 0;
        for row in rows {
            let cells: Vec<(usize, f32)> = row
                .iter()
                .enumerate()
                .filter(|(c, _)| !self.disabled[start + c])
                .map(|(c, x)| (start + c, *x))
                .collect();
            if !cells.is_empty() {
                out.push(cells);
            }
            start += row.len();
        }
        out
    }

    fn vertical(&self, rows: &[Vec<f32>], dir: isize) -> Option<usize> {
        let rows = self.enabled_rows(rows);
        let cur_row = rows
            .iter()
            .position(|r| r.iter().any(|(i, _)| *i == self.index))?;
        let centre = rows[cur_row].iter().find(|(i, _)| *i == self.index)?.1;
        let n = rows.len() as isize;
        let mut next = cur_row as isize + dir;
        if !(0..n).contains(&next) {
            if !self.wrap {
                return Some(self.index);
            }
            next = next.rem_euclid(n);
        }
        let mut best = self.index;
        let mut best_d = f32::INFINITY;
        for (i, x) in &rows[next as usize] {
            let d = (x - centre).abs();
            if d < best_d {
                best_d = d;
                best = *i;
            }
        }
        Some(best)
    }

    /// Whether the grid handles `key`. All six keys are handled.
    pub fn consumes(&self, _key: NavKey) -> bool {
        true
    }

    /// Apply a key. Left/Right step through the flat list; Up/Down jump to the nearest cell in the
    /// adjacent row. Returns whether the index changed.
    pub fn handle(&mut self, key: NavKey) -> bool {
        let items = enabled_items(&self.disabled);
        if !items.contains(&self.index) {
            return false;
        }
        let target = match key {
            NavKey::Home => items.first().copied(),
            NavKey::End => items.last().copied(),
            NavKey::Left => step_in(&items, self.index, -1, self.wrap),
            NavKey::Right => step_in(&items, self.index, 1, self.wrap),
            NavKey::Up | NavKey::Down => {
                let dir = if key == NavKey::Up { -1 } else { 1 };
                match &self.layout {
                    Layout::Linear => step_in(&items, self.index, dir, self.wrap),
                    Layout::Rows(rows) => self.vertical(rows, dir),
                }
            }
        };
        match target {
            Some(t) if t != self.index => {
                self.index = t;
                true
            }
            _ => false,
        }
    }
}

/// Next control index for Tab inside a scope. `current` is the focused control, if any.
/// Returns `None` when there are no controls.
pub fn tab_target(len: usize, current: Option<usize>, backwards: bool) -> Option<usize> {
    if len == 0 {
        return None;
    }
    Some(match current {
        None if backwards => len - 1,
        None => 0,
        Some(i) => {
            let d = if backwards { -1 } else { 1 };
            (i as isize + d).rem_euclid(len as isize) as usize
        }
    })
}

/// What to focus when a scope closes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Restore {
    /// The control that had focus when the scope opened.
    Previous(String),
    /// Run the app fallback (last scope closed, opener gone).
    Fallback,
    /// Nothing to do.
    Nothing,
}

/// Stack of open focus scopes (dialogs, menus). Only the top scope traps focus.
#[derive(Clone, Debug, Default)]
pub struct FocusScopes {
    stack: Vec<(u64, Option<String>)>,
    next_id: u64,
    fallback: bool,
}

impl FocusScopes {
    /// Empty stack, no fallback.
    pub fn new() -> Self {
        Self::default()
    }

    /// Say whether the app has a fallback focus target for when the last scope closes.
    pub fn set_fallback(&mut self, present: bool) {
        self.fallback = present;
    }

    /// Open a scope. `previous` is the opaque key of the control focused before. Returns the scope id.
    pub fn push(&mut self, previous: Option<String>) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        self.stack.push((id, previous));
        id
    }

    /// Number of open scopes.
    pub fn depth(&self) -> usize {
        self.stack.len()
    }

    /// Whether `id` is the top scope.
    pub fn is_top(&self, id: u64) -> bool {
        self.stack.last().map(|s| s.0) == Some(id)
    }

    /// Whether the scope must pull focus back to its container: it is the top scope and focus is outside it.
    pub fn needs_repair(&self, id: u64, focus_inside: bool) -> bool {
        self.is_top(id) && !focus_inside
    }

    /// Close a scope. `previous_alive` says whether its remembered opener still exists.
    pub fn pop(&mut self, id: u64, previous_alive: bool) -> Restore {
        let Some(pos) = self.stack.iter().position(|s| s.0 == id) else {
            return Restore::Nothing;
        };
        let (_, previous) = self.stack.remove(pos);
        match previous {
            Some(key) if previous_alive => Restore::Previous(key),
            _ if self.stack.is_empty() && self.fallback => Restore::Fallback,
            _ => Restore::Nothing,
        }
    }
}
