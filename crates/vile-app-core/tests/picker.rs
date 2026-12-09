//! Ports of the logic assertions of `components/Picker.test.ts`, plus the extracted keycode input
//! and modifier rules.
//!
//! Skipped (rendering, DOM or focus only):
//! - "keyboard > gives the category bar exactly one tab stop" (tabindex of DOM buttons).
//! - The focus and `api` call assertions inside the ported cases (`activeElement`, `keycodeView`,
//!   `choose` mocks): the caller of the state does those.

use vile_app_core::picker::*;
use vile_core::{HoldBehavior, KeyParts};
use vile_session::dto::{KeycodeView, SearchHitDto};

fn hit(
    name: &str,
    picker_label: &str,
    summary: &str,
    picker_group: &str,
    code: u16,
) -> SearchHitDto {
    SearchHitDto {
        name: name.to_string(),
        picker_label: picker_label.to_string(),
        summary: summary.to_string(),
        picker_group: picker_group.to_string(),
        description: format!("Full behavior for {name}."),
        insert: name.to_string(),
        complete: true,
        code: Some(code),
        label: name.to_string(),
        category: "Quantum".to_string(),
        group: "quantum".to_string(),
        matched: name.to_string(),
    }
}

fn swap() -> SearchHitDto {
    hit(
        "MAGIC_SWAP_CONTROL_CAPSLOCK",
        "Ctrl / Caps",
        "Swap keys",
        "Key remapping",
        0x7000,
    )
}
fn audio() -> SearchHitDto {
    hit(
        "AU_ON",
        "Audio on",
        "Keyboard sound",
        "Audio and click sounds",
        0x7000,
    )
}
fn restore() -> SearchHitDto {
    hit(
        "MAGIC_UNSWAP_CONTROL_CAPSLOCK",
        "Ctrl / Caps",
        "Restore keys",
        "Key remapping",
        0x7000,
    )
}

fn opened() -> PickerState {
    let mut state = PickerState::new();
    assert!(state.show("Quantum"));
    state
}

fn names(hits: &[&SearchHitDto]) -> Vec<String> {
    hits.iter().map(|h| h.name.clone()).collect()
}

/// vitest: components/Picker.test.ts "picker presentation > marks KC_NO and KC_TRNS cards for their theme fills"
#[test]
fn marks_kc_no_and_kc_trns_cards_for_their_theme_fills() {
    let no = hit("KC_NO", "No key", "No action", "Basic", 0);
    let transparent = hit("KC_TRNS", "▽", "Use lower layer", "Basic", 1);
    let no_tile = tile(&no, None);
    assert!(no_tile.no_key);
    assert_eq!(no_tile.title, "Full behavior for KC_NO.\nKC_NO");
    let trns_tile = tile(&transparent, None);
    assert!(trns_tile.transparent_key);
    assert_eq!(trns_tile.glyph, "▽");
    assert_eq!(trns_tile.title, "▽\nFull behavior for KC_TRNS.\nKC_TRNS");
}

/// vitest: components/Picker.test.ts "picker presentation > groups category families and keeps full behavior and raw names in tooltips"
#[test]
fn groups_category_families_and_keeps_full_behavior_and_raw_names_in_tooltips() {
    let hits = vec![swap(), audio(), restore()];
    let state = opened();
    let sections = state.sections(&hits);
    let headings: Vec<&str> = sections.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(headings, ["Key remapping", "Audio and click sounds"]);
    let group = &sections[0];
    let captions: Vec<String> = group.hits.iter().map(|h| tile(h, None).caption).collect();
    assert_eq!(captions, ["Swap keys", "Restore keys"]);
    let first = tile(group.hits[0], None);
    assert_eq!(first.glyph, "Ctrl / Caps");
    assert_eq!(
        first.title,
        format!("{}\n{}", swap().description, swap().name)
    );
    assert!(first.aria_label.contains(&swap().name));
}

/// vitest: components/Picker.test.ts "picker presentation > uses full behavior for builder previews while keeping their captions short"
#[test]
fn uses_full_behavior_for_builder_previews_while_keeping_their_captions_short() {
    let key = KeycodeView {
        code: 0x7000,
        wire: swap().name,
        label: swap().label,
        description: "Compact inspector heading".to_string(),
        tooltip: swap().description,
        category: "Quantum".to_string(),
        parts: KeyParts::Raw { code: 0x7000 },
    };
    let mut state = opened();
    state.select_category("Layers");
    assert_eq!(
        preview_title(&key),
        format!("{}\n{}", key.tooltip, key.wire)
    );
    let shown = format!("{}{}", preview_text(&key), state.build_kind.summary());
    assert!(!shown.contains(&key.tooltip));
    assert!(!shown.contains(&key.description));
}

/// vitest: components/Picker.test.ts "picker presentation > keeps ranked search results in order without category group headings"
#[test]
fn keeps_ranked_search_results_in_order_without_category_group_headings() {
    let hits = vec![audio(), restore(), swap()];
    let mut state = opened();
    state.set_query("anything");
    let sections = state.sections(&hits);
    assert!(sections.iter().all(|s| s.name.is_empty()));
    assert_eq!(
        names(&state.ordered(&hits)),
        [audio().name, restore().name, swap().name]
    );
}

/// vitest: components/Picker.test.ts "picker presentation > picks the highlighted search result with Enter, the first by default"
#[test]
fn picks_the_highlighted_search_result_with_enter_the_first_by_default() {
    let hits = vec![audio(), restore(), swap()];
    let mut state = opened();
    state.set_query("anything");
    let ordered = state.ordered(&hits);
    assert_eq!(ordered[state.highlight].name, audio().name);
    let count = ordered.len();
    assert_eq!(state.search_key("Enter", count), SearchKey::Pick(0));

    state.search_key("ArrowDown", count);
    state.search_key("ArrowDown", count);
    state.search_key("ArrowDown", count);
    assert_eq!(ordered[state.highlight].name, swap().name);
    assert_eq!(state.search_key("ArrowUp", count), SearchKey::Moved(1));
    assert_eq!(ordered[state.highlight].name, restore().name);
    assert_eq!(state.search_key("Enter", count), SearchKey::Pick(1));

    state.set_query("other");
    assert_eq!(ordered[state.highlight].name, audio().name);
}

/// vitest: components/Picker.test.ts "picker keyboard > opens the search popup on canvas-find-keycode and focuses its input"
#[test]
fn opens_the_search_popup_on_canvas_find_keycode() {
    let mut state = PickerState::new();
    assert!(!state.open);
    assert!(!state.find_keycode());
    assert!(state.open);
    assert!(state.searching);
    assert_eq!(state.anchor, SEARCH_ANCHOR);
}

/// vitest: components/Picker.test.ts "picker keyboard > returns focus to the element focused before canvas-find-keycode on Escape"
#[test]
fn escape_closes_the_search_popup_and_asks_to_restore_focus() {
    let mut state = PickerState::new();
    state.find_keycode();
    assert_eq!(state.escape(false), EscapeOutcome::Closed);
    assert!(!state.open);
}

/// vitest: components/Picker.test.ts "picker keyboard > closes the search popup when canvas-find-keycode fires again"
#[test]
fn closes_the_search_popup_when_canvas_find_keycode_fires_again() {
    let mut state = PickerState::new();
    state.find_keycode();
    assert!(state.open);
    assert!(state.find_keycode());
    assert!(!state.open);
}

/// vitest: components/Picker.test.ts "picker keyboard > walks a browsed category with arrows and picks the second tile in DOM order"
#[test]
fn walks_a_browsed_category_with_arrows_and_picks_the_second_tile_in_dom_order() {
    let hits = vec![swap(), audio(), restore()];
    let mut state = opened();
    let ordered = state.ordered(&hits);
    assert_eq!(names(&ordered), [swap().name, restore().name, audio().name]);
    assert_eq!(
        state.search_key("ArrowDown", ordered.len()),
        SearchKey::Moved(1)
    );
    assert_eq!(state.search_key("Enter", ordered.len()), SearchKey::Pick(1));
    assert_eq!(ordered[1].name, restore().name);
}

/// vitest: components/Picker.test.ts "picker keyboard > keeps the popup open on Escape inside the results grid and returns focus to the input"
#[test]
fn keeps_the_popup_open_on_escape_inside_the_results_grid() {
    let mut state = opened();
    assert_eq!(state.escape(true), EscapeOutcome::FocusSearch);
    assert!(state.open);
}

#[test]
fn the_same_category_button_closes_the_popup_and_another_switches_it() {
    let mut state = opened();
    assert!(!state.show("Quantum"));
    assert!(!state.open);
    assert!(state.show("Quantum"));
    assert!(state.show("Layers"));
    assert_eq!(state.build_kind, BuildKind::Mo);
    assert!(state.show("Modifiers"));
    assert_eq!(state.build_kind, BuildKind::Mt);
    assert!(state.building());
    state.set_query("x");
    assert!(!state.building());
}

#[test]
fn categories_come_from_the_catalog_hits_in_first_appearance_order() {
    let mut a = hit("A", "A", "", "g", 4);
    a.category = "Basic".to_string();
    let mut n = hit("N", "N", "", "g", 5);
    n.category = "Numbers and F-keys".to_string();
    let mut b = hit("B", "B", "", "g", 6);
    b.category = "Basic".to_string();
    let mut m = hit("M", "M", "", "g", 7);
    m.category = "Midi".to_string();
    let cats = categories(&[a, n, b, m]);
    let list: Vec<(&str, &str, &str)> = cats
        .iter()
        .map(|c| (c.name.as_str(), c.short.as_str(), c.title.as_str()))
        .collect();
    assert_eq!(
        list,
        [
            ("Basic", "Basic", "Basic"),
            ("Numbers and F-keys", "Numbers", "Numbers and function keys"),
            ("Midi", "Midi", "Midi"),
        ]
    );
}

#[test]
fn count_line_and_empty_notice_texts() {
    let mut state = opened();
    assert_eq!(state.count_line(true, 3), "Searching…");
    assert_eq!(state.count_line(false, 3), "3 results in Quantum");
    state.set_query(" ab ");
    assert_eq!(state.count_line(false, 1), "1 results for “ab” in Quantum");
    state.search_all();
    assert_eq!(state.count_line(false, 1), "1 results for “ab”");
    state.set_query("");
    assert_eq!(state.count_line(false, 2), "2 results in all keycodes");
    assert_eq!(
        state.empty_notice(false, false, 0).unwrap().text,
        "No matching keycodes. Try a name, alias, or wire code."
    );
    let mut cat = opened();
    let notice = cat.empty_notice(false, false, 0).unwrap();
    assert_eq!(notice.text, "No matches in Quantum. ");
    assert!(notice.offer_search_all);
    assert!(cat.empty_notice(true, false, 0).is_none());
    cat.select_category("Basic");
    assert_eq!(cat.popup_title(), "Basic");
    assert_eq!(cat.placeholder(), "Search Basic");
}

#[test]
fn target_text_follows_the_picker_mode() {
    let mut state = opened();
    assert_eq!(
        state.target_text(false, "Selected keys"),
        "Click to assign. Drag to assign another key."
    );
    assert_eq!(
        state.target_text(false, "No picker target"),
        "Drag a tile onto a key, or select a key first."
    );
    assert_eq!(
        state.target_text(true, "x"),
        "Choose the tap action. The hold behavior stays."
    );
    state.toggle_builder_base();
    assert_eq!(state.target_text(true, "x"), "Choose a builder tap key");
    state.build_kind = BuildKind::Lt;
    state.apply_base_choice(0x2a);
    assert_eq!(
        (state.tap, state.category.as_str(), state.builder_base),
        (0x2a, "Layers", false)
    );
}

#[test]
fn builder_parts_labels_and_targets() {
    assert_eq!(
        BuildKind::Lt.label(),
        "Layer when held, key when tapped (LT)"
    );
    assert_eq!(BuildKind::Osm.summary(), "Next keypress");
    assert_eq!(
        build_parts(BuildKind::Mt, 0, 8, 4),
        KeyParts::Tap {
            base: 4,
            wrap_mods: 0,
            hold: HoldBehavior::Mod { mods: 8 }
        }
    );
    assert_eq!(
        build_parts(BuildKind::Osm, 0, 8, 4),
        KeyParts::OneShot { mods: 8 }
    );
    assert_eq!(
        build_parts(BuildKind::Lm, 2, 8, 4),
        KeyParts::LayerMod { layer: 2, mods: 8 }
    );
    assert!(matches!(
        build_parts(BuildKind::Tt, 1, 8, 4),
        KeyParts::Layer { layer: 1, .. }
    ));
    assert_eq!(kinds_for_category("Layers").len(), 9);
    assert_eq!(kinds_for_category("Modifiers").len(), 3);
    assert_eq!(BuildKind::from_id("WRAP"), Some(BuildKind::Wrap));
}

#[test]
fn keycode_input_tokens_and_enter() {
    assert_eq!(COMPLETION_LIMIT, 12);
    assert_eq!(completion_token("LT(1, KC"), "1, KC");
    assert_eq!(completion_token("MO(2)"), "2");
    assert_eq!(completion_prefix("LT(1, KC"), "LT(");
    assert_eq!(completion_prefix("KC_A"), "");

    let mut input = KeycodeInput::new("LT(");
    let mut h = hit("KC_A", "A", "", "g", 4);
    h.insert = "KC_A".to_string();
    h.label = "A".to_string();
    input.set_hits(vec![h.clone()]);
    // Typed text resolves: it wins.
    let mut ok = |t: &str| Ok::<_, String>(format!("wire:{t}"));
    assert_eq!(input.submit(&mut ok), Submit::Wire("wire:LT(".to_string()));
    // The text does not resolve, the hit does not either: complete.
    let mut no = |_: &str| Err::<String, _>("bad".to_string());
    assert_eq!(input.submit(&mut no), Submit::Completed);
    assert_eq!(input.text, "LT(KC_A");
    // No hits: the error shows.
    let mut empty = KeycodeInput::new("zz");
    assert_eq!(empty.submit(&mut no), Submit::Error("bad".to_string()));
    assert_eq!(empty.error, "bad");
    // After the arrows moved, the hit wins without resolving the text.
    let mut moved = KeycodeInput::new("KC_");
    moved.set_hits(vec![h.clone(), h]);
    moved.arrow_down();
    moved.arrow_down();
    assert_eq!(moved.active, 1);
    let mut seen = Vec::new();
    let mut spy = |t: &str| {
        seen.push(t.to_string());
        Ok::<_, String>(t.to_string())
    };
    assert_eq!(moved.submit(&mut spy), Submit::Wire("KC_A".to_string()));
    assert_eq!(seen, ["KC_A"]);
    moved.arrow_up();
    moved.arrow_up();
    assert_eq!(moved.active, 0);
    let rows = moved.rows();
    assert!(rows[0].active);
    assert_eq!(rows[0].title, "Full behavior for KC_A.\nKC_A");
}

#[test]
fn modifier_toggles_and_sides() {
    assert_eq!(MOD_TOGGLES.map(|(_, n)| n), ["Ctrl", "Shift", "Alt", "Gui"]);
    assert_eq!(toggle_mod(Some(0), 8), 8);
    assert_eq!(toggle_mod(Some(9), 8), 1);
    assert_eq!(toggle_mod(Some(8), 8), 0);
    assert_eq!(toggle_mod(Some(24), 8), 0);
    assert_eq!(toggle_mod(None, 2), 2);
    assert_eq!(mod_pressed(None, 1).id(), "mixed");
    assert_eq!(mod_pressed(Some(5), 4), Pressed::On);
    assert_eq!(mod_pressed(Some(5), 2), Pressed::Off);
    assert_eq!(mod_side(Some(24)), ModSide::Right);
    assert_eq!(set_mod_side(Some(8), ModSide::Right), 24);
    assert_eq!(set_mod_side(Some(24), ModSide::Left), 8);
    assert_eq!(set_mod_side(Some(0), ModSide::Right), 0);
    let view = ModifiersView {
        value: None,
        disabled: true,
        reason: String::new(),
    };
    assert!(view.show_mixed());
    assert_eq!(view.reason_line(), None);
    assert_eq!(view.group_label(), "Modifiers unavailable");
}

/// Not in vitest: the category bar keeps the core's order whatever order the hits arrive in.
#[test]
fn categories_follow_the_core_order() {
    let hit = |category: &str| {
        let mut h = swap();
        h.category = category.to_string();
        h
    };
    let hits = [
        hit("Custom"),
        hit("Media"),
        hit("Basic"),
        hit("Layers"),
        hit("Basic"),
    ];
    let names: Vec<String> = vile_app_core::picker::categories(&hits)
        .into_iter()
        .map(|c| c.name)
        .collect();
    assert_eq!(names, ["Basic", "Layers", "Media", "Custom"]);
}
