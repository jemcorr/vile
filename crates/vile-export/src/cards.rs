//! Feature cards below the layer grid, ported from the feature part of `app/src/lib/layer-export.ts`:
//! combos, macros, tap dances, key overrides and alt repeat keys.

use std::collections::BTreeMap;

use vile_app_core::bits::{self, MOD_BITS, MOD_LABELS, has_bit};
use vile_app_core::style::keycap_kind;

use crate::plan::{HEADING_LINE, Measure, PADDING, Weight, wrap_title};

// Feature cards reuse the editor keycap and spacing values (--space-1..5 = 4/8/12/16/24px).
pub const CAP: f64 = 44.0;
pub const CAP_GAP: f64 = 8.0;
pub const CARD_GAP: f64 = 12.0;
pub const CARD_PAD: f64 = 12.0;
pub const CARD_MIN: f64 = 320.0;
pub const CARD_RADIUS: f64 = 12.0;
pub const HEADING_GAP: f64 = 12.0;
pub const TITLE_LINE: f64 = 20.0;
pub const BODY_LINE: f64 = 18.0;
pub const BLOCK_GAP: f64 = 10.0;
pub const CHIP_PAD: f64 = 10.0;
pub const CHIP_PAD_Y: f64 = 5.0;
pub const CHIP_LINE: f64 = 16.0;
pub const CHIP_RADIUS: f64 = 8.0;
pub const CAPTION_LINE: f64 = 14.0;
pub const CAPTION_GAP: f64 = 4.0;
pub const ARROW_WIDTH: f64 = 24.0;

/// Font size and weight of each text role (`FONT` in the TypeScript).
pub const HEADING_FONT: (f32, Weight) = (20.0, Weight::Semibold);
pub const TITLE_FONT: (f32, Weight) = (15.0, Weight::Semibold);
pub const BODY_FONT: (f32, Weight) = (13.0, Weight::Regular);
pub const CAPTION_FONT: (f32, Weight) = (11.0, Weight::Regular);
pub const ARROW_FONT: (f32, Weight) = (16.0, Weight::Regular);

/// A feature with its own card section.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FeatureName {
    Combo,
    Macro,
    TapDance,
    KeyOverride,
    AltRepeat,
}

impl FeatureName {
    /// The sections in editor order.
    pub const ALL: [FeatureName; 5] = [
        FeatureName::Combo,
        FeatureName::Macro,
        FeatureName::TapDance,
        FeatureName::KeyOverride,
        FeatureName::AltRepeat,
    ];

    /// The section heading.
    pub fn heading(self) -> &'static str {
        match self {
            FeatureName::Combo => "Combos",
            FeatureName::Macro => "Macros",
            FeatureName::TapDance => "Tap dances",
            FeatureName::KeyOverride => "Key overrides",
            FeatureName::AltRepeat => "Alt repeat",
        }
    }

    /// The word before the number in a card title.
    fn entry_label(self) -> &'static str {
        match self {
            FeatureName::Combo => "Combo",
            FeatureName::Macro => "Macro",
            FeatureName::TapDance => "Tap dance",
            FeatureName::KeyOverride => "Key override",
            FeatureName::AltRepeat => "Alt repeat",
        }
    }
}

/// A keycode label at a path such as `combo[0][1]`, from the document's keycode view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Keycode {
    pub code: u16,
    pub category: String,
    pub label: String,
}

/// A combo slot. `keys` has four trigger positions; `"KC_NO"` marks an empty one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Combo {
    pub index: usize,
    pub keys: Vec<String>,
    pub output: String,
    pub output_label: String,
}

/// One action of a macro. `kind` is the TypeScript kind: `"tap"`, `"down"`, `"up"`, `"text"` or `"delay"`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MacroAction {
    pub kind: String,
    pub keys: Vec<String>,
    pub text: String,
    pub delay: u32,
}

/// A macro slot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MacroSlot {
    pub index: usize,
    pub actions: Vec<MacroAction>,
}

/// A tap dance slot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TapDance {
    pub index: usize,
    pub on_tap: String,
    pub on_hold: String,
    pub on_double_tap: String,
    pub on_tap_hold: String,
    pub tapping_term: u16,
}

/// A key override slot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyOverride {
    pub index: usize,
    pub trigger: String,
    pub replacement: String,
    /// Bit `i` set means the override is active on layer `i`.
    pub layers: u16,
    pub trigger_mods: u8,
}

/// An alt repeat key slot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AltRepeat {
    pub index: usize,
    pub keycode: String,
    pub alt_keycode: String,
    pub allowed_mods: u8,
    pub options: u8,
}

/// Everything the feature cards read. Keycode paths are the same as the TypeScript (`combo[0][1]`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Features {
    /// The number of layers in the layout; key overrides list at most the first 16.
    pub layer_count: usize,
    pub keycodes: BTreeMap<String, Keycode>,
    pub combo_names: BTreeMap<usize, String>,
    pub macro_names: BTreeMap<usize, String>,
    pub combos: Vec<Combo>,
    pub macros: Vec<MacroSlot>,
    pub tap_dances: Vec<TapDance>,
    pub key_overrides: Vec<KeyOverride>,
    pub alt_repeat_keys: Vec<AltRepeat>,
}

/// A drawn piece of a card. Positions are relative to the block origin.
#[derive(Debug, Clone, PartialEq)]
pub enum Part {
    /// A keycap. `kind` is the keycap kind id (`"modTap"`, `"basic"`, ...).
    Cap {
        x: f64,
        y: f64,
        kind: &'static str,
        label: String,
    },
    /// A rounded box with one or more lines of text.
    Chip {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        lines: Vec<String>,
    },
    /// Text whose `y` is the top of the line.
    Text {
        x: f64,
        y: f64,
        text: String,
        size: f32,
        weight: Weight,
        tone: Tone,
        align: Align,
    },
}

/// Text color role: the foreground or the muted color.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Foreground,
    Muted,
}

/// Horizontal text alignment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
}

/// A block of card content. `y` is the top edge relative to the card.
#[derive(Debug, Clone, PartialEq)]
pub struct Block {
    pub y: f64,
    pub h: f64,
    pub parts: Vec<Part>,
}

/// One card.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub feature: FeatureName,
    pub index: usize,
    pub title: Vec<String>,
    pub blocks: Vec<Block>,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// One feature section: a heading and its cards.
#[derive(Debug, Clone, PartialEq)]
pub struct Section {
    pub feature: FeatureName,
    pub heading: &'static str,
    pub y: f64,
    pub height: f64,
    pub entries: Vec<Entry>,
}

struct Item {
    w: f64,
    h: f64,
    parts: Vec<Part>,
}

struct Content {
    feature: FeatureName,
    index: usize,
    title: String,
    blocks: Vec<Block>,
}

fn shift(part: &Part, dx: f64, dy: f64) -> Part {
    let mut moved = part.clone();
    match &mut moved {
        Part::Cap { x, y, .. } | Part::Chip { x, y, .. } | Part::Text { x, y, .. } => {
            *x += dx;
            *y += dy;
        }
    }
    moved
}

/// Places items left to right and wraps them at `width`.
fn flow(items: &[Item], width: f64) -> Block {
    let mut parts = Vec::new();
    let (mut x, mut y, mut row_h) = (0.0, 0.0, 0.0_f64);
    for item in items {
        if x > 0.0 && x + item.w > width {
            x = 0.0;
            y += row_h + CAP_GAP;
            row_h = 0.0;
        }
        parts.extend(item.parts.iter().map(|part| shift(part, x, y)));
        x += item.w + CAP_GAP;
        row_h = row_h.max(item.h);
    }
    let h = if items.is_empty() { 0.0 } else { y + row_h };
    Block { y: 0.0, h, parts }
}

fn cap_item(keycode: Option<&Keycode>, fallback: &str) -> Item {
    let kind = keycode.map_or("other", |k| keycap_kind(k.code, &k.category).id());
    let label = keycode
        .map(|k| k.label.as_str())
        .filter(|label| !label.is_empty())
        .unwrap_or(fallback)
        .to_string();
    Item {
        w: CAP,
        h: CAP,
        parts: vec![Part::Cap {
            x: 0.0,
            y: 0.0,
            kind,
            label,
        }],
    }
}

fn arrow_item() -> Item {
    Item {
        w: ARROW_WIDTH,
        h: CAP,
        parts: vec![Part::Text {
            x: ARROW_WIDTH / 2.0,
            y: (CAP - 18.0) / 2.0,
            text: "→".into(),
            size: ARROW_FONT.0,
            weight: ARROW_FONT.1,
            tone: Tone::Muted,
            align: Align::Center,
        }],
    }
}

/// A keycap with a caption above it, as used for each tap dance action.
fn captioned_cap_item(
    caption: &str,
    keycode: Option<&Keycode>,
    fallback: &str,
    measure: &dyn Measure,
) -> Item {
    let w = CAP.max(f64::from(measure.text_width(caption, CAPTION_FONT.0, CAPTION_FONT.1)).ceil());
    let cap = cap_item(keycode, fallback);
    let offset_y = CAPTION_LINE + CAPTION_GAP;
    let mut parts = vec![Part::Text {
        x: w / 2.0,
        y: 0.0,
        text: caption.into(),
        size: CAPTION_FONT.0,
        weight: CAPTION_FONT.1,
        tone: Tone::Muted,
        align: Align::Center,
    }];
    parts.extend(
        cap.parts
            .iter()
            .map(|part| shift(part, (w - CAP) / 2.0, offset_y)),
    );
    Item {
        w,
        h: offset_y + CAP,
        parts,
    }
}

fn body_width(measure: &dyn Measure, text: &str) -> f64 {
    f64::from(measure.text_width(text, BODY_FONT.0, BODY_FONT.1))
}

fn chip_item(text: &str, width: f64, measure: &dyn Measure) -> Item {
    let lines = wrap_title(text, width - 2.0 * CHIP_PAD, &|value| {
        body_width(measure, value)
    });
    let widest = lines
        .iter()
        .map(|line| body_width(measure, line))
        .fold(f64::NEG_INFINITY, f64::max);
    let w = width.min(widest.ceil() + 2.0 * CHIP_PAD);
    let h = lines.len() as f64 * CHIP_LINE + 2.0 * CHIP_PAD_Y;
    Item {
        w,
        h,
        parts: vec![Part::Chip {
            x: 0.0,
            y: 0.0,
            w,
            h,
            lines,
        }],
    }
}

fn text_block(text: &str, width: f64, measure: &dyn Measure) -> Block {
    let lines = wrap_title(text, width, &|value| body_width(measure, value));
    let h = lines.len() as f64 * BODY_LINE;
    let parts = lines
        .into_iter()
        .enumerate()
        .map(|(i, line)| Part::Text {
            x: 0.0,
            y: i as f64 * BODY_LINE,
            text: line,
            size: BODY_FONT.0,
            weight: BODY_FONT.1,
            tone: Tone::Muted,
            align: Align::Left,
        })
        .collect();
    Block { y: 0.0, h, parts }
}

fn mod_labels(mask: u32) -> String {
    let names: Vec<&str> = MOD_BITS
        .iter()
        .filter(|bit| has_bit(mask, bit.bit))
        .map(|bit| bits::lookup(MOD_LABELS, bit.name).unwrap_or(bit.name))
        .collect();
    if names.is_empty() {
        "none".into()
    } else {
        names.join(", ")
    }
}

fn title(feature: FeatureName, index: usize, name: Option<&str>) -> String {
    let base = format!("{} {index}", feature.entry_label());
    match name.filter(|name| !name.is_empty()) {
        Some(name) => format!("{base} · {name}"),
        None => base,
    }
}

/// Entry content for every feature with at least one set slot, in editor order.
fn feature_contents(features: &Features, measure: &dyn Measure, width: f64) -> Vec<Content> {
    let mut contents = Vec::new();
    let keycode = |path: String| features.keycodes.get(&path);

    for combo in &features.combos {
        let mut items: Vec<Item> = combo
            .keys
            .iter()
            .enumerate()
            .filter(|(_, key)| key.as_str() != "KC_NO")
            .map(|(i, key)| cap_item(keycode(format!("combo[{}][{i}]", combo.index)), key))
            .collect();
        if items.is_empty() && combo.output == "KC_NO" {
            continue;
        }
        if combo.output != "KC_NO" {
            let label = if combo.output_label.is_empty() {
                &combo.output
            } else {
                &combo.output_label
            };
            items.push(arrow_item());
            items.push(cap_item(
                keycode(format!("combo[{}][4]", combo.index)),
                label,
            ));
        }
        contents.push(Content {
            feature: FeatureName::Combo,
            index: combo.index,
            title: title(
                FeatureName::Combo,
                combo.index,
                features.combo_names.get(&combo.index).map(String::as_str),
            ),
            blocks: vec![flow(&items, width)],
        });
    }

    for slot in &features.macros {
        if slot.actions.is_empty() {
            continue;
        }
        let mut items = Vec::new();
        for (i, action) in slot.actions.iter().enumerate() {
            if action.kind == "text" {
                items.push(chip_item(&format!("\"{}\"", action.text), width, measure));
            } else if action.kind == "delay" {
                items.push(chip_item(&format!("{} ms", action.delay), width, measure));
            } else {
                let labels: Vec<String> = action
                    .keys
                    .iter()
                    .enumerate()
                    .filter(|(_, key)| key.as_str() != "KC_NO")
                    .map(|(k, key)| {
                        keycode(format!("macro[{}][{i}][{}]", slot.index, k + 1))
                            .map(|k| k.label.clone())
                            .filter(|label| !label.is_empty())
                            .unwrap_or_else(|| key.clone())
                    })
                    .collect();
                if labels.is_empty() {
                    continue;
                }
                let prefix = match action.kind.as_str() {
                    "down" => "↓",
                    "up" => "↑",
                    _ => "",
                };
                items.push(chip_item(
                    &format!("{prefix}{}", labels.join(" + ")),
                    width,
                    measure,
                ));
            }
        }
        if items.is_empty() {
            continue;
        }
        contents.push(Content {
            feature: FeatureName::Macro,
            index: slot.index,
            title: title(
                FeatureName::Macro,
                slot.index,
                features.macro_names.get(&slot.index).map(String::as_str),
            ),
            blocks: vec![flow(&items, width)],
        });
    }

    const TAP_NAMES: [&str; 4] = ["Tap", "Hold", "Double tap", "Tap and hold"];
    for dance in &features.tap_dances {
        let keys = [
            &dance.on_tap,
            &dance.on_hold,
            &dance.on_double_tap,
            &dance.on_tap_hold,
        ];
        if keys.iter().all(|key| key.as_str() == "KC_NO") {
            continue;
        }
        let items: Vec<Item> = keys
            .iter()
            .enumerate()
            .filter(|(_, key)| key.as_str() != "KC_NO")
            .map(|(j, key)| {
                captioned_cap_item(
                    TAP_NAMES[j],
                    keycode(format!("tap_dance[{}][{j}]", dance.index)),
                    key,
                    measure,
                )
            })
            .collect();
        contents.push(Content {
            feature: FeatureName::TapDance,
            index: dance.index,
            title: title(FeatureName::TapDance, dance.index, None),
            blocks: vec![
                flow(&items, width),
                text_block(
                    &format!("Tapping term {} ms", dance.tapping_term),
                    width,
                    measure,
                ),
            ],
        });
    }

    // The editor's layer checkboxes cover at most 16 layers, so "all layers" means every one of those.
    let layer_indexes: Vec<u32> = (0..features.layer_count.min(16) as u32).collect();
    for ko in &features.key_overrides {
        if ko.trigger == "KC_NO" && ko.replacement == "KC_NO" {
            continue;
        }
        let mut items = Vec::new();
        if ko.trigger != "KC_NO" {
            items.push(cap_item(
                keycode(format!("key_override[{}].trigger", ko.index)),
                &ko.trigger,
            ));
        }
        items.push(arrow_item());
        if ko.replacement != "KC_NO" {
            items.push(cap_item(
                keycode(format!("key_override[{}].replacement", ko.index)),
                &ko.replacement,
            ));
        }
        let mut blocks = vec![flow(&items, width)];
        if ko.trigger_mods != 0 {
            blocks.push(text_block(
                &format!("Trigger mods: {}", mod_labels(u32::from(ko.trigger_mods))),
                width,
                measure,
            ));
        }
        let layers = u32::from(ko.layers);
        if !layer_indexes.iter().all(|&i| has_bit(layers, i)) {
            let active: Vec<String> = layer_indexes
                .iter()
                .filter(|&&i| has_bit(layers, i))
                .map(|i| format!("L{i}"))
                .collect();
            let text = if active.is_empty() {
                "none".to_string()
            } else {
                active.join(", ")
            };
            blocks.push(text_block(&format!("Layers: {text}"), width, measure));
        }
        contents.push(Content {
            feature: FeatureName::KeyOverride,
            index: ko.index,
            title: title(FeatureName::KeyOverride, ko.index, None),
            blocks,
        });
    }

    for repeat in &features.alt_repeat_keys {
        let set = repeat.keycode != "KC_NO"
            || repeat.alt_keycode != "KC_NO"
            || repeat.allowed_mods != 0
            || repeat.options != 0;
        if !set {
            continue;
        }
        let mut items = Vec::new();
        if repeat.keycode != "KC_NO" {
            items.push(cap_item(
                keycode(format!("alt_repeat_key[{}].keycode", repeat.index)),
                &repeat.keycode,
            ));
        }
        items.push(arrow_item());
        if repeat.alt_keycode != "KC_NO" {
            items.push(cap_item(
                keycode(format!("alt_repeat_key[{}].alt_keycode", repeat.index)),
                &repeat.alt_keycode,
            ));
        }
        let mut blocks = vec![flow(&items, width)];
        // All eight modifier bits set means every modifier is allowed, so no line is needed.
        if repeat.allowed_mods != u8::MAX {
            blocks.push(text_block(
                &format!(
                    "Allowed mods: {}",
                    mod_labels(u32::from(repeat.allowed_mods))
                ),
                width,
                measure,
            ));
        }
        contents.push(Content {
            feature: FeatureName::AltRepeat,
            index: repeat.index,
            title: title(FeatureName::AltRepeat, repeat.index, None),
            blocks,
        });
    }
    contents
}

/// One section per feature below the layer grid, starting at `top`. Returns the sections and the
/// bottom edge of the sheet. Cards fill the layer grid width with the same outer padding.
pub fn layout_features(
    features: &Features,
    measure: &dyn Measure,
    sheet_width: f64,
    top: f64,
) -> (Vec<Section>, f64) {
    let inner = sheet_width - 2.0 * PADDING;
    let columns = (((inner + CARD_GAP) / (CARD_MIN + CARD_GAP)).floor()).max(1.0) as usize;
    let card_width = (inner - (columns as f64 - 1.0) * CARD_GAP) / columns as f64;
    let content_width = card_width - 2.0 * CARD_PAD;
    let measure_title =
        |text: &str| f64::from(measure.text_width(text, TITLE_FONT.0, TITLE_FONT.1));
    let contents = feature_contents(features, measure, content_width);
    let mut sections = Vec::new();
    let mut y = top;
    for feature in FeatureName::ALL {
        let cards: Vec<&Content> = contents
            .iter()
            .filter(|content| content.feature == feature)
            .collect();
        if cards.is_empty() {
            continue;
        }
        let mut entries = Vec::new();
        let mut row_top = y + HEADING_LINE + HEADING_GAP;
        for row in cards.chunks(columns) {
            let mut placed: Vec<Entry> = row
                .iter()
                .enumerate()
                .map(|(column, card)| {
                    let title = wrap_title(&card.title, content_width, &measure_title);
                    let mut cursor = CARD_PAD + title.len() as f64 * TITLE_LINE + BLOCK_GAP;
                    let count = card.blocks.len();
                    let blocks = card
                        .blocks
                        .iter()
                        .enumerate()
                        .map(|(i, block)| {
                            let placed = Block {
                                y: cursor,
                                h: block.h,
                                parts: block.parts.clone(),
                            };
                            cursor += block.h + if i + 1 < count { BLOCK_GAP } else { 0.0 };
                            placed
                        })
                        .collect();
                    Entry {
                        feature,
                        index: card.index,
                        title,
                        blocks,
                        x: PADDING + column as f64 * (card_width + CARD_GAP),
                        y: row_top,
                        w: card_width,
                        h: cursor + CARD_PAD,
                    }
                })
                .collect();
            // Cards in one row share a height so their borders line up.
            let row_height = placed.iter().map(|entry| entry.h).fold(0.0, f64::max);
            for entry in &mut placed {
                entry.h = row_height;
            }
            entries.extend(placed);
            row_top += row_height + CARD_GAP;
        }
        let grid_bottom = row_top - CARD_GAP;
        sections.push(Section {
            feature,
            heading: feature.heading(),
            y,
            height: grid_bottom + PADDING - y,
            entries,
        });
        y = grid_bottom + PADDING;
    }
    (sections, y)
}
