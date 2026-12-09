//! Pure state and rules of the key picker, the keycode input and the modifier toggles
//! (extracted from `Picker.svelte`, `KeycodeInput.svelte` and `Modifiers.svelte`).

use vile_core::KeyParts;
use vile_core::keycode::LayerOp;
use vile_session::dto::{KeycodeView, SearchHitDto, ViewModel};

use crate::bits::{has_bit, toggle_bit};
use crate::registry::hit_label;

// ---------------------------------------------------------------- categories

/// One button of the category bar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PickerCategory {
    /// The category name as the catalog gives it. Also the `category` of its hits.
    pub name: String,
    /// The text on the button.
    pub short: String,
    /// The tooltip of the button.
    pub title: String,
}

/// The text on a category button: a few long names are shortened.
pub fn short_category(name: &str) -> String {
    match name {
        "Numbers and F-keys" => "Numbers",
        "Modifiers" => "Mods",
        other => other,
    }
    .to_string()
}

/// The tooltip of a category button.
pub fn category_title(name: &str) -> String {
    match name {
        "Numbers and F-keys" => "Numbers and function keys",
        "Modifiers" => "Modifiers, mod-tap and modifier builders",
        "Layers" => "Layer keys and layer-tap builders",
        other => other,
    }
    .to_string()
}

/// The category bar built from catalog data: the distinct `category` of the hits of an empty
/// search, in the core's picker order. Categories the core does not know (custom keycodes,
/// MIDI) follow in order of first appearance.
pub fn categories(hits: &[SearchHitDto]) -> Vec<PickerCategory> {
    let mut out: Vec<PickerCategory> = Vec::new();
    for hit in hits {
        if !out.iter().any(|c| c.name == hit.category) {
            out.push(PickerCategory {
                short: short_category(&hit.category),
                title: category_title(&hit.category),
                name: hit.category.clone(),
            });
        }
    }
    // Known categories keep the core's picker order; others follow in first-appearance order.
    let rank = |name: &str| {
        vile_core::keycode::PickerCategory::ALL
            .iter()
            .position(|c| c.as_str() == name)
            .unwrap_or(usize::MAX)
    };
    out.sort_by_key(|c| rank(&c.name));
    out
}

/// The anchor name of the search button.
pub const SEARCH_ANCHOR: &str = "Search";
/// The `aria-label` of the search button.
pub const SEARCH_BUTTON_LABEL: &str = "Search all keycodes";
/// The tooltip of the search button.
pub const SEARCH_BUTTON_TITLE: &str = "Search all keys, names and aliases";
/// The `aria-label` of the picker root.
pub const PICKER_ROOT_LABEL: &str = "Key finder";
/// The `aria-label` of the category bar.
pub const CATEGORY_BAR_LABEL: &str = "Keycode categories";
/// The `aria-label` of the popup.
pub const POPUP_LABEL: &str = "Keycode picker";
/// The `aria-label` of the search input.
pub const SEARCH_INPUT_LABEL: &str = "Search keycodes";
/// The `aria-label` of the close button.
pub const CLOSE_LABEL: &str = "Close key picker";
/// The tooltip of the close button.
pub const CLOSE_TITLE: &str = "Close key picker · Esc";
/// The text of the close button.
pub const CLOSE_TEXT: &str = "×";
/// The `aria-label` of a results section without a name.
pub const RESULTS_SECTION_LABEL: &str = "Search results";
/// The text of the button that widens a category search to all keycodes.
pub const SEARCH_ALL_BUTTON: &str = "Search all keycodes";
/// The text of the status line while a search runs.
pub const SEARCHING_TEXT: &str = "Searching…";
/// The text of the tile glyph of KC_TRNS.
pub const TRANSPARENT_GLYPH: &str = "▽";
/// The label of the builder's tap-key button.
pub const CHOOSE_TAP_KEY: &str = "Choose tap key";
/// The label of the builder's kind selector.
pub const BUILD_LABEL: &str = "Build";

// ------------------------------------------------------------------ builders

/// A builder kind of the Layers and Modifiers categories.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuildKind {
    Mo,
    To,
    Tg,
    Tt,
    Osl,
    Df,
    Pdf,
    Lt,
    Lm,
    Mt,
    Wrap,
    Osm,
}

/// The builder kinds of the Layers category, in menu order.
pub const LAYER_KINDS: [BuildKind; 9] = [
    BuildKind::Mo,
    BuildKind::To,
    BuildKind::Tg,
    BuildKind::Tt,
    BuildKind::Osl,
    BuildKind::Df,
    BuildKind::Pdf,
    BuildKind::Lt,
    BuildKind::Lm,
];

/// The builder kinds of the Modifiers category, in menu order.
pub const MOD_KINDS: [BuildKind; 3] = [BuildKind::Mt, BuildKind::Wrap, BuildKind::Osm];

impl BuildKind {
    /// The TS id: "MO", "WRAP" and so on.
    pub fn id(self) -> &'static str {
        match self {
            BuildKind::Mo => "MO",
            BuildKind::To => "TO",
            BuildKind::Tg => "TG",
            BuildKind::Tt => "TT",
            BuildKind::Osl => "OSL",
            BuildKind::Df => "DF",
            BuildKind::Pdf => "PDF",
            BuildKind::Lt => "LT",
            BuildKind::Lm => "LM",
            BuildKind::Mt => "MT",
            BuildKind::Wrap => "WRAP",
            BuildKind::Osm => "OSM",
        }
    }

    /// The kind with this TS id.
    pub fn from_id(id: &str) -> Option<BuildKind> {
        LAYER_KINDS
            .iter()
            .chain(MOD_KINDS.iter())
            .copied()
            .find(|k| k.id() == id)
    }

    /// The menu text (`buildLabels`).
    pub fn label(self) -> &'static str {
        match self {
            BuildKind::Mo => "Momentary layer (MO)",
            BuildKind::To => "Switch layer (TO)",
            BuildKind::Tg => "Toggle layer (TG)",
            BuildKind::Tt => "Tap toggle layer (TT)",
            BuildKind::Osl => "One-shot layer (OSL)",
            BuildKind::Df => "Default layer (DF)",
            BuildKind::Pdf => "Persistent default layer (PDF)",
            BuildKind::Lt => "Layer when held, key when tapped (LT)",
            BuildKind::Lm => "Layer with modifiers (LM)",
            BuildKind::Mt => "Modifier when held, key when tapped (MT)",
            BuildKind::Wrap => "Key with modifiers (WRAP)",
            BuildKind::Osm => "One-shot modifiers (OSM)",
        }
    }

    /// The short caption under the preview tile (`buildSummaries`).
    pub fn summary(self) -> &'static str {
        match self {
            BuildKind::Mo => "While held",
            BuildKind::To => "Switch layer",
            BuildKind::Tg => "Toggle layer",
            BuildKind::Tt => "Hold / tap-toggle",
            BuildKind::Osl => "Next keypress",
            BuildKind::Df => "Until reset",
            BuildKind::Pdf => "Save default",
            BuildKind::Lt => "Hold layer / tap key",
            BuildKind::Lm => "Layer + modifiers",
            BuildKind::Mt => "Hold mods / tap key",
            BuildKind::Wrap => "Key + modifiers",
            BuildKind::Osm => "Next keypress",
        }
    }

    /// Whether the builder shows the layer buttons.
    pub fn uses_layer(self) -> bool {
        LAYER_KINDS.contains(&self)
    }

    /// Whether the builder shows the modifier toggles.
    pub fn uses_mods(self) -> bool {
        matches!(
            self,
            BuildKind::Mt | BuildKind::Wrap | BuildKind::Osm | BuildKind::Lm
        )
    }

    /// Whether the builder shows the "Choose tap key" button.
    pub fn uses_tap(self) -> bool {
        matches!(self, BuildKind::Mt | BuildKind::Wrap | BuildKind::Lt)
    }

    /// The highest layer index the kind accepts: 15 for LT and LM, else 31.
    pub fn max_layer(self) -> usize {
        if matches!(self, BuildKind::Lt | BuildKind::Lm) {
            15
        } else {
            31
        }
    }
}

/// The kinds the builder menu offers in a category: the layer kinds in "Layers", else the modifier kinds.
pub fn kinds_for_category(category: &str) -> &'static [BuildKind] {
    if category == "Layers" {
        &LAYER_KINDS
    } else {
        &MOD_KINDS
    }
}

/// The parts the builder composes into the preview keycode.
pub fn build_parts(kind: BuildKind, layer: u8, mods: u8, tap: u16) -> KeyParts {
    use vile_core::HoldBehavior as Hold;
    match kind {
        BuildKind::Lt => KeyParts::Tap {
            base: tap,
            wrap_mods: 0,
            hold: Hold::Layer { layer },
        },
        BuildKind::Mt => KeyParts::Tap {
            base: tap,
            wrap_mods: 0,
            hold: Hold::Mod { mods },
        },
        BuildKind::Wrap => KeyParts::Tap {
            base: tap,
            wrap_mods: mods,
            hold: Hold::None,
        },
        BuildKind::Osm => KeyParts::OneShot { mods },
        BuildKind::Lm => KeyParts::LayerMod { layer, mods },
        other => KeyParts::Layer {
            op: match other {
                BuildKind::To => LayerOp::To,
                BuildKind::Tg => LayerOp::Tg,
                BuildKind::Tt => LayerOp::Tt,
                BuildKind::Osl => LayerOp::Osl,
                BuildKind::Df => LayerOp::Df,
                BuildKind::Pdf => LayerOp::Pdf,
                _ => LayerOp::Mo,
            },
            layer,
        },
    }
}

/// One layer button of the builder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayerButton {
    /// The layer index.
    pub index: usize,
    /// The button text: "Name (L2)" for a named layer, else "Layer 2".
    pub label: String,
    /// True when the kind cannot target this layer.
    pub disabled: bool,
    /// True for the chosen layer.
    pub active: bool,
}

/// The layer buttons of the builder: one per layer of the document.
pub fn layer_buttons(kind: BuildKind, view: &ViewModel, layer: usize) -> Vec<LayerButton> {
    (0..view.layer_count)
        .map(|i| LayerButton {
            index: i,
            label: match view.names.layers.get(&i).filter(|n| !n.is_empty()) {
                Some(name) => format!("{name} (L{i})"),
                None => format!("Layer {i}"),
            },
            disabled: i > kind.max_layer(),
            active: layer == i,
        })
        .collect()
}

/// The line under the builder: the kind's label, plus the target layer for layer kinds.
pub fn build_target(kind: BuildKind, view: &ViewModel, layer: usize) -> String {
    let mut text = kind.label().to_string();
    if kind.uses_layer() {
        let name = view
            .names
            .layers
            .get(&layer)
            .filter(|n| !n.is_empty())
            .cloned()
            .unwrap_or_else(|| format!("layer {layer}"));
        text.push_str(&format!(", target {name}"));
    }
    text
}

/// The tooltip of the preview tile.
pub fn preview_title(preview: &KeycodeView) -> String {
    format!("{}\n{}", preview.tooltip, preview.wire)
}

/// The text of the preview tile: the label on one line.
pub fn preview_text(preview: &KeycodeView) -> String {
    preview.label.replace('\n', " ")
}

// --------------------------------------------------------------------- tiles

/// What a keycode tile shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tile {
    /// The keycode name (`data-hit`).
    pub name: String,
    /// The main text: the picker label, or ▽ for KC_TRNS.
    pub glyph: String,
    /// The small caption.
    pub caption: String,
    /// The tooltip.
    pub title: String,
    /// The accessible name.
    pub aria_label: String,
    /// KC_NO card.
    pub no_key: bool,
    /// KC_TRNS card.
    pub transparent_key: bool,
    /// The picker label is longer than five UTF-16 units, so it uses the small font.
    pub word_label: bool,
}

/// The tile of a hit. `view` supplies macro names and bodies for macro tooltips.
pub fn tile(hit: &SearchHitDto, view: Option<&ViewModel>) -> Tile {
    Tile {
        name: hit.name.clone(),
        glyph: if hit.code == Some(1) {
            TRANSPARENT_GLYPH.to_string()
        } else {
            hit.picker_label.clone()
        },
        caption: hit.summary.clone(),
        title: macro_tooltip(hit, view),
        aria_label: format!("{}. {} ({})", hit.picker_label, hit.description, hit.name),
        no_key: hit.code == Some(0),
        transparent_key: hit.code == Some(1),
        word_label: hit.picker_label.encode_utf16().count() > 5,
    }
}

/// The tooltip of a tile: description and name, plus the macro name and actions for macro tiles.
pub fn macro_tooltip(hit: &SearchHitDto, view: Option<&ViewModel>) -> String {
    if hit.code == Some(1) {
        return format!("{}\n{}\n{}", hit.picker_label, hit.description, hit.name);
    }
    if hit.category != "Macros" {
        return format!("{}\n{}", hit.description, hit.name);
    }
    let rest = hit.name.get(1..).unwrap_or("").trim();
    let index = if rest.is_empty() {
        Some(0)
    } else {
        rest.parse::<usize>().ok()
    };
    let name = index
        .and_then(|i| view.and_then(|v| v.names.macros.get(&i)))
        .cloned()
        .unwrap_or_default();
    let body = index
        .and_then(|i| view.and_then(|v| v.macros.get(i)))
        .map(|m| {
            m.actions
                .iter()
                .map(|a| match a.kind.as_str() {
                    "text" => a.text.clone(),
                    "delay" => format!("{} ms", a.delay),
                    kind => format!("{kind} {}", a.keys.join(" + ")),
                })
                .collect::<Vec<_>>()
                .join("; ")
        })
        .unwrap_or_default();
    format!("{}\n{}\n{name}\n{body}", hit.description, hit.name)
}

/// A group of tiles under a heading. The name is empty for search results.
#[derive(Debug, Clone, PartialEq)]
pub struct Section<'a> {
    /// The heading, or "" for none.
    pub name: String,
    /// The hits of the group.
    pub hits: Vec<&'a SearchHitDto>,
}

// -------------------------------------------------------------------- state

/// What Escape did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EscapeOutcome {
    /// The popup is closed: nothing to do.
    Ignored,
    /// Focus returns to the search input; the popup stays open.
    FocusSearch,
    /// The popup closed; restore the focus saved when it opened.
    Closed,
}

/// What the search input did with a key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchKey {
    /// Not handled.
    Ignored,
    /// The highlight moved to this index of the ordered tiles; scroll it into view.
    Moved(usize),
    /// Enter: choose the tile at this index.
    Pick(usize),
}

/// What the empty result list says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmptyNotice {
    /// The sentence.
    pub text: String,
    /// True when a "Search all keycodes" button follows the text.
    pub offer_search_all: bool,
}

/// The picker's own state: popup, category, query, builder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PickerState {
    /// The popup is open.
    pub open: bool,
    /// The popup searches all keycodes instead of one category.
    pub searching: bool,
    /// The button that opened the popup: a category name or "Search".
    pub anchor: String,
    /// The shown category.
    pub category: String,
    /// The search text.
    pub query: String,
    /// The builder kind.
    pub build_kind: BuildKind,
    /// The builder layer.
    pub layer: u8,
    /// The builder modifiers.
    pub mods: u8,
    /// The builder tap key code.
    pub tap: u16,
    /// The next chosen tile becomes the builder's tap key.
    pub builder_base: bool,
    /// The highlighted tile index.
    pub highlight: usize,
}

impl Default for PickerState {
    fn default() -> Self {
        PickerState {
            open: false,
            searching: false,
            anchor: String::new(),
            category: "Basic".to_string(),
            query: String::new(),
            build_kind: BuildKind::Mo,
            layer: 0,
            mods: 8,
            tap: 4,
            builder_base: false,
            highlight: 0,
        }
    }
}

impl PickerState {
    /// The initial state.
    pub fn new() -> Self {
        Self::default()
    }

    /// Closes the popup.
    pub fn hide(&mut self) {
        self.open = false;
    }

    /// A pointer press outside the popup closes it.
    pub fn pointer_down_outside(&mut self) {
        if self.open {
            self.hide();
        }
    }

    /// Escape: back to the input from the results, else close.
    pub fn escape(&mut self, focus_in_results: bool) -> EscapeOutcome {
        if !self.open {
            return EscapeOutcome::Ignored;
        }
        if focus_in_results {
            return EscapeOutcome::FocusSearch;
        }
        self.hide();
        EscapeOutcome::Closed
    }

    /// Picks a category: Layers and Modifiers also reset the builder kind.
    pub fn select_category(&mut self, next: &str) {
        self.category = next.to_string();
        if next == "Layers" {
            self.build_kind = BuildKind::Mo;
        }
        if next == "Modifiers" {
            self.build_kind = BuildKind::Mt;
        }
    }

    /// Activates the category button `next`, or "Search". The same button on an open popup closes it
    /// and returns false; otherwise the popup opens (true).
    pub fn show(&mut self, next: &str) -> bool {
        let search = next == SEARCH_ANCHOR;
        let same_view = if search {
            self.searching
        } else {
            !self.searching && self.category == next
        };
        if self.open && same_view && self.anchor == next {
            self.hide();
            return false;
        }
        self.anchor = next.to_string();
        self.searching = search;
        self.set_query("");
        if !search {
            self.select_category(next);
            self.set_query("");
        }
        self.open = true;
        true
    }

    /// The find-keycode shortcut: closes an open search popup (true), else opens the search (false).
    pub fn find_keycode(&mut self) -> bool {
        if self.open && self.searching {
            self.hide();
            return true;
        }
        self.show(SEARCH_ANCHOR);
        false
    }

    /// Sets the search text. The highlight returns to the first tile.
    pub fn set_query(&mut self, query: &str) {
        self.query = query.to_string();
        self.highlight = 0;
    }

    /// The button "Search all keycodes".
    pub fn search_all(&mut self) {
        self.searching = true;
    }

    /// The button "Choose tap key": toggles tap-key choosing and shows the Basic category.
    pub fn toggle_builder_base(&mut self) {
        self.builder_base = !self.builder_base;
        self.category = "Basic".to_string();
    }

    /// A tile was chosen while choosing the builder's tap key: stores its code and goes back to
    /// the builder's category.
    pub fn apply_base_choice(&mut self, code: u16) {
        self.tap = code;
        self.builder_base = false;
        self.searching = false;
        self.query.clear();
        self.category = if matches!(
            self.build_kind,
            BuildKind::Mt | BuildKind::Wrap | BuildKind::Osm
        ) {
            "Modifiers"
        } else {
            "Layers"
        }
        .to_string();
    }

    /// The builder is on screen: browsing Layers or Modifiers without a query.
    pub fn building(&self) -> bool {
        !self.searching
            && self.query.trim().is_empty()
            && (self.category == "Layers" || self.category == "Modifiers")
    }

    /// The popup heading.
    pub fn popup_title(&self) -> String {
        if self.searching {
            "All keycodes".to_string()
        } else {
            self.category.clone()
        }
    }

    /// The placeholder of the search input.
    pub fn placeholder(&self) -> String {
        if self.searching {
            "Search all keycodes".to_string()
        } else {
            format!("Search {}", self.category)
        }
    }

    /// The hint line under the input. `target` is the picker target text of the app.
    pub fn target_text(&self, choosing_base: bool, target: &str) -> &'static str {
        if self.builder_base {
            "Choose a builder tap key"
        } else if choosing_base {
            "Choose the tap action. The hold behavior stays."
        } else if target.starts_with("No picker") {
            "Drag a tile onto a key, or select a key first."
        } else {
            "Click to assign. Drag to assign another key."
        }
    }

    /// The complete hits of the search that belong to the shown view.
    pub fn visible<'a>(&self, hits: &'a [SearchHitDto]) -> Vec<&'a SearchHitDto> {
        hits.iter()
            .filter(|h| h.complete && (self.searching || h.category == self.category))
            .collect()
    }

    /// The result sections: a query keeps the core's relevance order in one unnamed section;
    /// browsing groups by picker group (prefixed by category when searching all).
    pub fn sections<'a>(&self, hits: &'a [SearchHitDto]) -> Vec<Section<'a>> {
        let visible = self.visible(hits);
        if !self.query.trim().is_empty() {
            return vec![Section {
                name: String::new(),
                hits: visible,
            }];
        }
        let mut groups: Vec<Section<'a>> = Vec::new();
        for hit in visible {
            let name = if self.searching {
                format!("{} · {}", hit.category, hit.picker_group)
            } else {
                hit.picker_group.clone()
            };
            match groups.iter_mut().find(|g| g.name == name) {
                Some(group) => group.hits.push(hit),
                None => groups.push(Section {
                    name,
                    hits: vec![hit],
                }),
            }
        }
        groups
    }

    /// The tiles in screen order, which is the order the arrow keys walk.
    pub fn ordered<'a>(&self, hits: &'a [SearchHitDto]) -> Vec<&'a SearchHitDto> {
        self.sections(hits)
            .into_iter()
            .flat_map(|s| s.hits)
            .collect()
    }

    /// The status line under the builder.
    pub fn count_line(&self, searching_now: bool, visible: usize) -> String {
        count_line(
            searching_now,
            visible,
            &self.query,
            self.searching,
            &self.category,
        )
    }

    /// The sentence shown when nothing matches, once a search finished without error.
    pub fn empty_notice(
        &self,
        searching_now: bool,
        has_error: bool,
        visible: usize,
    ) -> Option<EmptyNotice> {
        if searching_now || has_error || visible != 0 {
            return None;
        }
        Some(if self.searching {
            EmptyNotice {
                text: "No matching keycodes. Try a name, alias, or wire code.".to_string(),
                offer_search_all: false,
            }
        } else {
            EmptyNotice {
                text: format!("No matches in {}. ", self.category),
                offer_search_all: true,
            }
        })
    }

    /// Handles a key pressed in the search input over `count` ordered tiles.
    pub fn search_key(&mut self, key: &str, count: usize) -> SearchKey {
        if self.building() || count == 0 {
            return SearchKey::Ignored;
        }
        match key {
            "ArrowDown" | "ArrowUp" => {
                let next = if key == "ArrowDown" {
                    self.highlight as isize + 1
                } else {
                    self.highlight as isize - 1
                };
                self.highlight = next.clamp(0, count as isize - 1) as usize;
                SearchKey::Moved(self.highlight)
            }
            "Enter" => SearchKey::Pick(self.highlight),
            _ => SearchKey::Ignored,
        }
    }
}

/// The status line: "Searching…" or "N results", with the query and the scope.
pub fn count_line(
    searching_now: bool,
    visible: usize,
    query: &str,
    searching_all: bool,
    category: &str,
) -> String {
    if searching_now {
        return SEARCHING_TEXT.to_string();
    }
    let q = query.trim();
    let quoted = if q.is_empty() {
        String::new()
    } else {
        format!(" for “{q}”")
    };
    let scope = if searching_all {
        if q.is_empty() {
            " in all keycodes".to_string()
        } else {
            String::new()
        }
    } else {
        format!(" in {category}")
    };
    format!("{visible} results{quoted}{scope}")
}

// ------------------------------------------------------------ keycode input

/// The number of matches the keycode input asks for.
pub const COMPLETION_LIMIT: usize = 12;
/// The `aria-label` of the keycode input.
pub const KEYCODE_INPUT_LABEL: &str = "keycode";

/// The part after the last "(", or the whole text, without a trailing ")".
pub fn completion_token(value: &str) -> &str {
    let rest = match value.rfind('(') {
        Some(open) => &value[open + 1..],
        None => value,
    };
    rest.strip_suffix(')').unwrap_or(rest)
}

/// The text up to and including the last "(", or "".
pub fn completion_prefix(value: &str) -> &str {
    match value.rfind('(') {
        Some(open) => &value[..=open],
        None => "",
    }
}

/// One row of the completion list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompletionRow {
    /// The tooltip: description, newline, name.
    pub title: String,
    /// The code name column.
    pub name: String,
    /// The label column, empty when it repeats the name.
    pub label: String,
    /// The highlighted row.
    pub active: bool,
}

/// What Enter did in the keycode input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Submit {
    /// A resolved wire code to hand to the caller.
    Wire(String),
    /// The text was completed with the highlighted hit; run the search again.
    Completed,
    /// Show this error under the input.
    Error(String),
    /// Nothing to do.
    Nothing,
}

/// The keycode input's state: text, up to 12 hits, highlight.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct KeycodeInput {
    /// The typed text.
    pub text: String,
    /// The latest hits.
    pub hits: Vec<SearchHitDto>,
    /// The highlighted hit.
    pub active: usize,
    /// The arrow keys moved the highlight since the last search.
    pub moved: bool,
    /// The error under the input.
    pub error: String,
}

impl KeycodeInput {
    /// A fresh input with initial text.
    pub fn new(initial: &str) -> Self {
        KeycodeInput {
            text: initial.to_string(),
            ..Self::default()
        }
    }

    /// The query for the core search (use with `COMPLETION_LIMIT`).
    pub fn search_query(&self) -> &str {
        completion_token(&self.text)
    }

    /// A search starts: the error clears.
    pub fn begin_search(&mut self) {
        self.error.clear();
    }

    /// The results of the latest search arrived.
    pub fn set_hits(&mut self, hits: Vec<SearchHitDto>) {
        self.hits = hits;
        self.active = 0;
        self.moved = false;
    }

    /// The rows of the list.
    pub fn rows(&self) -> Vec<CompletionRow> {
        self.hits
            .iter()
            .enumerate()
            .map(|(i, h)| CompletionRow {
                title: format!("{}\n{}", h.description, h.name),
                name: h.name.clone(),
                label: hit_label(&h.name, &h.label),
                active: i == self.active,
            })
            .collect()
    }

    /// ArrowDown.
    pub fn arrow_down(&mut self) {
        let last = self.hits.len().saturating_sub(1);
        self.active = (self.active + 1).min(last);
        self.moved = true;
    }

    /// ArrowUp.
    pub fn arrow_up(&mut self) {
        self.active = self.active.saturating_sub(1);
        self.moved = true;
    }

    /// Replaces the token with a hit's insert text. The caller then searches again.
    pub fn complete(&mut self, hit: &SearchHitDto) {
        self.text = format!("{}{}", completion_prefix(&self.text), hit.insert);
    }

    /// Tab: completes with the highlighted hit. Returns true when it did.
    pub fn tab(&mut self) -> bool {
        match self.hits.get(self.active).cloned() {
            Some(hit) => {
                self.complete(&hit);
                true
            }
            None => false,
        }
    }

    /// Enter. `resolve` turns text into a wire code or an error message. The highlighted result
    /// wins once the arrows moved it; otherwise the typed text wins when it resolves, else the
    /// highlighted (first) result. A result that does not resolve, such as `LT(`, is completed
    /// into the text.
    pub fn submit(&mut self, resolve: &mut dyn FnMut(&str) -> Result<String, String>) -> Submit {
        let hit = self.hits.get(self.active).cloned();
        let first = if self.moved && hit.is_some() {
            None
        } else {
            Some(resolve(&self.text))
        };
        if let Some(Ok(wire)) = first {
            return Submit::Wire(wire);
        }
        if let Some(hit) = hit {
            let candidate = format!("{}{}", completion_prefix(&self.text), hit.insert);
            return match resolve(&candidate) {
                Ok(wire) => Submit::Wire(wire),
                Err(_) => {
                    self.complete(&hit);
                    Submit::Completed
                }
            };
        }
        match first {
            Some(Err(error)) => {
                self.error = error.clone();
                Submit::Error(error)
            }
            _ => Submit::Nothing,
        }
    }
}

// ---------------------------------------------------------------- modifiers

/// The four modifier toggles: bit mask and text.
pub const MOD_TOGGLES: [(u8, &str); 4] = [(1, "Ctrl"), (2, "Shift"), (4, "Alt"), (8, "Gui")];
/// The side that right-hand modifiers add.
pub const RIGHT_SIDE_BIT: u8 = 16;
/// The text shown when the selected keys differ.
pub const MIXED_TEXT: &str = "Mixed";
/// The `aria-label` of the toggle group.
pub const MODIFIERS_LABEL: &str = "Modifiers";
/// The `aria-label` of the toggle group when it is disabled without a reason.
pub const MODIFIERS_UNAVAILABLE_LABEL: &str = "Modifiers unavailable";
/// The text before the side radios.
pub const SIDE_TEXT: &str = "Side";
/// The `aria-label` of the side radios.
pub const SIDE_LABEL: &str = "Modifier side";

/// The pressed state of a modifier toggle (`aria-pressed`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pressed {
    /// The keys differ.
    Mixed,
    /// The bit is set.
    On,
    /// The bit is clear.
    Off,
}

impl Pressed {
    /// The `aria-pressed` value.
    pub fn id(self) -> &'static str {
        match self {
            Pressed::Mixed => "mixed",
            Pressed::On => "true",
            Pressed::Off => "false",
        }
    }
}

/// The side radios.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModSide {
    Left,
    Right,
}

impl ModSide {
    /// Both sides in display order.
    pub const ALL: [ModSide; 2] = [ModSide::Left, ModSide::Right];

    /// The TS id: "left" or "right".
    pub fn id(self) -> &'static str {
        match self {
            ModSide::Left => "left",
            ModSide::Right => "right",
        }
    }

    /// The radio text.
    pub fn name(self) -> &'static str {
        match self {
            ModSide::Left => "Left",
            ModSide::Right => "Right",
        }
    }

    /// The radio tooltip.
    pub fn title(self) -> &'static str {
        match self {
            ModSide::Left => "Left-hand modifiers",
            ModSide::Right => "Right-hand modifiers",
        }
    }
}

/// The `aria-pressed` state of the toggle for `bit`.
pub fn mod_pressed(value: Option<u8>, bit: u8) -> Pressed {
    match value {
        None => Pressed::Mixed,
        Some(v) if has_bit(u32::from(v), bit.trailing_zeros()) => Pressed::On,
        Some(_) => Pressed::Off,
    }
}

/// The new modifier value after a toggle press. A value without Ctrl/Shift/Alt/Gui becomes 0.
pub fn toggle_mod(value: Option<u8>, bit: u8) -> u8 {
    let next = toggle_bit(u32::from(value.unwrap_or(0)), bit.trailing_zeros()) as u8;
    if next & 15 == 0 { 0 } else { next }
}

/// The checked side for a value.
pub fn mod_side(value: Option<u8>) -> ModSide {
    if value.unwrap_or(0) & RIGHT_SIDE_BIT != 0 {
        ModSide::Right
    } else {
        ModSide::Left
    }
}

/// The new modifier value after a side press. A value without Ctrl/Shift/Alt/Gui becomes 0.
pub fn set_mod_side(value: Option<u8>, side: ModSide) -> u8 {
    let v = value.unwrap_or(0);
    if v & 15 == 0 {
        0
    } else {
        (v & 15)
            | if side == ModSide::Right {
                RIGHT_SIDE_BIT
            } else {
                0
            }
    }
}

/// What the modifier control shows for one value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModifiersView {
    /// The shared value, or None for "Mixed".
    pub value: Option<u8>,
    /// The control is disabled.
    pub disabled: bool,
    /// Why it is disabled.
    pub reason: String,
}

impl ModifiersView {
    /// The reason line, shown only while disabled.
    pub fn reason_line(&self) -> Option<&str> {
        (self.disabled && !self.reason.is_empty()).then_some(self.reason.as_str())
    }

    /// Whether the word "Mixed" shows.
    pub fn show_mixed(&self) -> bool {
        self.value.is_none()
    }

    /// The `aria-label` of the toggle group.
    pub fn group_label(&self) -> &str {
        if !self.disabled {
            MODIFIERS_LABEL
        } else if self.reason.is_empty() {
            MODIFIERS_UNAVAILABLE_LABEL
        } else {
            &self.reason
        }
    }

    /// The group takes a tab stop of its own, so keyboard users can reach the reason.
    pub fn group_focusable(&self) -> bool {
        self.disabled
    }

    /// The tooltip of the whole control.
    pub fn title(&self) -> &str {
        &self.reason
    }
}
