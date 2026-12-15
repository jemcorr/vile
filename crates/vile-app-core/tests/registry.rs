//! Ports of `shortcuts.test.ts`, `palette.test.ts`, `keymap.test.ts` and `keycode-hits.test.ts`,
//! plus rule tests on the registry data.

use std::collections::HashSet;

use vile_app_core::geometry::Dir;
use vile_app_core::modes::Mode;
use vile_app_core::registry::*;

/// The key event that a combo produces on the platform, with only its own modifiers down.
fn event_for(combo: &Combo, platform: Platform) -> KeyLike {
    let mac = platform == Platform::Mac;
    KeyLike {
        key: combo.key.to_string(),
        meta_key: combo.primary && mac,
        ctrl_key: (combo.primary && !mac) || combo.ctrl,
        shift_key: combo.shift,
        alt_key: combo.alt,
    }
}

fn ids() -> Vec<CommandId> {
    SHORTCUTS.iter().map(|s| s.id).collect()
}

fn key(k: &str) -> KeyLike {
    KeyLike {
        key: k.into(),
        ctrl_key: false,
        meta_key: false,
        shift_key: false,
        alt_key: false,
    }
}

fn meta(k: &str) -> KeyLike {
    KeyLike {
        meta_key: true,
        ..key(k)
    }
}

fn ctrl(k: &str) -> KeyLike {
    KeyLike {
        ctrl_key: true,
        ..key(k)
    }
}

fn shift(mut e: KeyLike) -> KeyLike {
    e.shift_key = true;
    e
}

fn alt(mut e: KeyLike) -> KeyLike {
    e.alt_key = true;
    e
}

fn mac_action(e: &KeyLike) -> Option<Action> {
    action_for(Mode::Normal, e, "MacIntel")
}

fn cmd(id: &str) -> &'static PaletteCommand {
    let id = CommandId::from_id(id).unwrap();
    COMMANDS.iter().find(|c| c.id == id).unwrap()
}

fn cid(id: &str) -> CommandId {
    CommandId::from_id(id).unwrap()
}

fn first_ids(query: &str) -> Vec<&'static str> {
    filter_commands(query, COMMANDS)
        .iter()
        .map(|c| c.id.id())
        .collect()
}

/// vitest: lib/shortcuts.test.ts "shortcut registry > matches every combo to its own shortcut on MacIntel"
#[test]
fn matches_every_combo_mac() {
    every_combo(Platform::Mac);
}

/// vitest: lib/shortcuts.test.ts "shortcut registry > matches every combo to its own shortcut on Linux x86_64"
#[test]
fn matches_every_combo_linux() {
    every_combo(Platform::Other);
}

fn every_combo(p: Platform) {
    for entry in SHORTCUTS {
        for combo in entry.combos(p) {
            assert_eq!(
                match_shortcut(&event_for(combo, p), &ids(), p),
                Some(entry.id)
            );
        }
    }
}

fn no_shared(p: Platform) {
    let keys: Vec<_> = SHORTCUTS
        .iter()
        .flat_map(|s| s.combos(p).iter())
        .map(|c| (c.key, c.primary, c.shift, c.alt, c.ctrl))
        .collect();
    let set: HashSet<_> = keys.iter().collect();
    assert_eq!(set.len(), keys.len());
}

/// vitest: lib/shortcuts.test.ts "shortcut registry > has no combo shared by two shortcuts on MacIntel"
#[test]
fn no_shared_combo_mac() {
    no_shared(Platform::Mac);
}

/// vitest: lib/shortcuts.test.ts "shortcut registry > has no combo shared by two shortcuts on Linux x86_64"
#[test]
fn no_shared_combo_linux() {
    no_shared(Platform::Other);
}

/// vitest: lib/shortcuts.test.ts "shortcut registry > labels shortcuts with the platform's glyphs or names"
#[test]
fn labels_shortcuts() {
    let f = |id: &str, p: &str| format_shortcut(cid(id), p);
    assert_eq!(f("save", "MacIntel"), "⌘S");
    assert_eq!(f("save", "Linux x86_64"), "Ctrl+S");
    assert_eq!(f("saveAs", "MacIntel"), "⇧⌘S");
    assert_eq!(f("saveAs", "Win32"), "Ctrl+Shift+S");
    assert_eq!(f("redo", "MacIntel"), "⇧⌘Z");
    assert_eq!(f("redo", "Win32"), "Ctrl+Shift+Z");
    assert_eq!(f("zoomOut", "MacIntel"), "⌘−");
    assert_eq!(f("clearKeys", "MacIntel"), "Delete");
    assert_eq!(f("nextRegion", "MacIntel"), "⌃Tab");
    assert_eq!(f("nextRegion", "Linux x86_64"), "Ctrl+Tab");
    assert_eq!(f("previousRegion", "Win32"), "Ctrl+Shift+Tab");
    assert_eq!(f("workspace3", "MacIntel"), "⌘3");
    assert_eq!(f("renameLayer", "MacIntel"), "⌘R");
    assert_eq!(f("renameLayer", "Linux x86_64"), "Ctrl+R");
    assert_eq!(f("contextMenu", "MacIntel"), "⌥Enter");
    assert_eq!(f("contextMenu", "Win32"), "Alt+Enter");
    assert_eq!(f("selectAll", "MacIntel"), "⌘A");
    assert_eq!(f("selectAll", "Linux x86_64"), "Ctrl+A");
    assert_eq!(shortcut(cid("selectAll")).label, "Select all");
    assert_eq!(f("findKeycode", "MacIntel"), "⌘F");
    assert_eq!(f("findKeycode", "Linux x86_64"), "Ctrl+F");
    assert_eq!(f("shortcuts", "MacIntel"), "⌘/");
    assert_eq!(f("shortcuts", "Win32"), "Ctrl+/");
    let find = shortcut(cid("findKeycode"));
    assert_eq!(
        (find.label, find.in_text, find.scope),
        ("Find a keycode", true, Scope::Global)
    );
    assert_eq!(shortcut(cid("shortcuts")).label, "Keyboard shortcuts");
}

/// vitest: lib/shortcuts.test.ts "shortcut registry > matches Cmd+F and Ctrl+/ on their platforms only"
#[test]
fn cmd_f_and_ctrl_slash() {
    let all = ids();
    let m = |e: &KeyLike, p| match_shortcut(e, &all, p);
    assert_eq!(m(&meta("f"), Platform::Mac), Some(cid("findKeycode")));
    assert_eq!(m(&ctrl("f"), Platform::Mac), None);
    assert_eq!(m(&ctrl("f"), Platform::Other), Some(cid("findKeycode")));
    assert_eq!(m(&meta("/"), Platform::Mac), Some(cid("shortcuts")));
    assert_eq!(m(&ctrl("/"), Platform::Other), Some(cid("shortcuts")));
    assert_eq!(m(&ctrl("/"), Platform::Mac), None);
}

/// vitest: lib/shortcuts.test.ts "shortcut registry > matches nothing for Ctrl+Alt+S on Linux"
#[test]
fn ctrl_alt_s_linux() {
    assert_eq!(
        match_shortcut(&alt(ctrl("s")), &ids(), Platform::Other),
        None
    );
}

/// vitest: lib/shortcuts.test.ts "key hints > lists no F-key text"
#[test]
fn hints_have_no_f_keys() {
    for hint in KEY_HINTS {
        for text in [hint.label, hint.keys.mac, hint.keys.other] {
            let bytes = text.as_bytes();
            for i in 0..bytes.len() {
                let boundary_before = i == 0 || !bytes[i - 1].is_ascii_alphanumeric();
                if bytes[i] == b'F' && boundary_before {
                    let digits = bytes[i + 1..]
                        .iter()
                        .take_while(|b| b.is_ascii_digit())
                        .count();
                    let after = bytes.get(i + 1 + digits);
                    assert!(
                        digits == 0 || after.is_some_and(|b| b.is_ascii_alphanumeric()),
                        "F-key text in {text:?}"
                    );
                }
            }
        }
    }
}

/// vitest: lib/shortcuts.test.ts "acceleratorFor > gives the first mac combo as a Tauri accelerator"
#[test]
fn accelerators() {
    let a = |id: &str| accelerator_for(cid(id)).unwrap();
    assert_eq!(a("saveAs"), "CmdOrCtrl+Shift+S");
    assert_eq!(a("nextRegion"), "Ctrl+Tab");
    assert_eq!(a("workspace3"), "CmdOrCtrl+3");
    assert_eq!(a("zoomOut"), "CmdOrCtrl+-");
}

/// vitest: lib/shortcuts.test.ts "acceleratorFor > returns null for an unknown id"
#[test]
fn accelerator_unknown() {
    assert_eq!(CommandId::from_id("noSuchShortcut"), None);
    assert_eq!(accelerator_for(cid("exportPng")), None);
}

/// vitest: lib/palette.test.ts "filterCommands > returns everything for an empty query"
#[test]
fn filter_empty() {
    let all: Vec<_> = COMMANDS.iter().collect();
    assert_eq!(filter_commands("", COMMANDS), all);
    assert_eq!(filter_commands("   ", COMMANDS), all);
}

/// vitest: lib/palette.test.ts "filterCommands > ranks prefix and word matches first"
#[test]
fn filter_ranks() {
    assert_eq!(first_ids("save")[0], "save");
    assert_eq!(first_ids("save")[1], "saveAs");
    assert_eq!(first_ids("swap")[0], "swapKeys");
    assert_eq!(first_ids("git")[0], "diffGit");
    assert_eq!(first_ids("UNDO")[0], "undo");
}

/// vitest: lib/palette.test.ts "filterCommands > matches subsequences and drops non-matches"
#[test]
fn filter_subsequence() {
    assert!(first_ids("mrr").contains(&"mirrorLeftToRight"));
    assert!(first_ids("xyzzy").is_empty());
}

/// vitest: lib/palette.test.ts "filterCommands > has unique ids"
#[test]
fn unique_ids() {
    let ids: HashSet<_> = COMMANDS.iter().map(|c| c.id).collect();
    assert_eq!(ids.len(), COMMANDS.len());
}

/// vitest: lib/palette.test.ts "filterCommands > shows the platform primary modifier"
#[test]
fn palette_platform_modifier() {
    assert_eq!(shortcut_label(cid("save"), "Win32"), "Ctrl+S");
    assert_eq!(shortcut_label(cid("redo"), "Win32"), "Ctrl+Shift+Z");
    assert_eq!(shortcut_label(cid("save"), "MacIntel"), "⌘S");
    assert_eq!(shortcut_label(cid("redo"), "MacIntel"), "⇧⌘Z");
}

/// vitest: lib/palette.test.ts "parseLayerArg > accepts layer numbers in range"
#[test]
fn layer_arg_ok() {
    assert_eq!(parse_layer_arg("0", 10), Some(0));
    assert_eq!(parse_layer_arg(" 9 ", 10), Some(9));
}

/// vitest: lib/palette.test.ts "parseLayerArg > rejects everything else"
#[test]
fn layer_arg_rejects() {
    for text in ["10", "-1", "1.5", "", "two"] {
        assert_eq!(parse_layer_arg(text, 10), None, "{text:?}");
    }
}

/// vitest: lib/palette.test.ts "zoom commands > lists the three view commands with their shortcuts"
#[test]
fn zoom_commands() {
    for (id, title, label) in [
        ("zoomIn", "View: zoom in", "⌘="),
        ("zoomOut", "View: zoom out", "⌘−"),
        ("zoomFit", "View: fit keyboard", "⌘0"),
    ] {
        assert_eq!(cmd(id).title, title);
        assert_eq!(shortcut_label(cid(id), "MacIntel"), label);
    }
    let zoom = first_ids("zoom");
    assert!(zoom.contains(&"zoomIn") && zoom.contains(&"zoomOut"));
}

/// vitest: lib/palette.test.ts "update commands > list four commands with exact titles, no argument and no shortcut"
#[test]
fn update_commands() {
    let ids = [
        "checkUpdates",
        "restartToUpdate",
        "autoUpdatesOff",
        "autoUpdatesOn",
    ];
    let found: Vec<_> = COMMANDS
        .iter()
        .filter(|c| ids.contains(&c.id.id()))
        .map(|c| {
            (
                c.id.id(),
                c.title,
                c.arg.id(),
                shortcut_label(c.id, "MacIntel"),
            )
        })
        .collect();
    let expected = [
        ("checkUpdates", "Check for updates"),
        ("restartToUpdate", "Restart to update"),
        ("autoUpdatesOff", "Updates: turn off automatic checks"),
        ("autoUpdatesOn", "Updates: turn on automatic checks"),
    ];
    assert_eq!(found.len(), 4);
    for (f, (id, title)) in found.iter().zip(expected) {
        assert_eq!((f.0, f.1, f.2, f.3.as_str()), (id, title, "none", ""));
    }
}

/// vitest: lib/palette.test.ts "update commands > do not blame a missing layout"
#[test]
fn update_commands_no_layout() {
    for id in [
        "checkUpdates",
        "restartToUpdate",
        "autoUpdatesOff",
        "autoUpdatesOn",
    ] {
        assert_eq!(command_reason(cid(id), None, false), "");
    }
    assert_eq!(
        command_reason(cid("save"), None, false),
        "Open a layout first"
    );
}

/// vitest: lib/palette.test.ts "view, theme and help commands > lists each new command with its exact title and argument"
#[test]
fn view_theme_help_commands() {
    for (id, title, arg) in [
        ("panelKeymap", "Panel: keymap", "none"),
        ("themeSystem", "Theme: follow system", "none"),
        ("themeLight", "Theme: light", "none"),
        ("themeDark", "Theme: dark", "none"),
        ("viewKeyboard", "View: keyboard layout", "none"),
        ("viewMatrix", "View: matrix", "none"),
        (
            "toggleInspector",
            "View: show or hide the inspector",
            "none",
        ),
        ("goToLayer", "Layer: go to…", "layer"),
        ("findKeycode", "Find a keycode", "none"),
        ("shortcuts", "Help: keyboard shortcuts", "none"),
    ] {
        let c = cmd(id);
        assert_eq!((c.id.id(), c.title, c.arg.id()), (id, title, arg));
    }
}

/// vitest: lib/palette.test.ts "view, theme and help commands > works without a layout for theme and shortcut help only"
#[test]
fn no_layout_reasons() {
    for id in ["themeSystem", "themeLight", "themeDark", "shortcuts"] {
        assert_eq!(command_reason(cid(id), None, false), "");
    }
    for id in ["viewMatrix", "goToLayer", "findKeycode"] {
        assert_eq!(command_reason(cid(id), None, false), "Open a layout first");
    }
}

/// vitest: lib/palette.test.ts "view, theme and help commands > labels find and shortcut help from the registry"
#[test]
fn find_and_help_labels() {
    for (p, find, help) in [("MacIntel", "⌘F", "⌘/"), ("Win32", "Ctrl+F", "Ctrl+/")] {
        assert_eq!(shortcut_label(cid("findKeycode"), p), find);
        assert_eq!(shortcut_label(cid("shortcuts"), p), help);
    }
}

/// vitest: lib/keymap.test.ts "actionFor in normal mode > moves with arrows, extending with Shift"
#[test]
fn moves_with_arrows() {
    assert_eq!(
        mac_action(&key("ArrowLeft")),
        Some(Action::Move {
            dir: Dir::Left,
            extend: false
        })
    );
    assert_eq!(
        mac_action(&key("ArrowDown")),
        Some(Action::Move {
            dir: Dir::Down,
            extend: false
        })
    );
    assert_eq!(
        mac_action(&shift(key("ArrowRight"))),
        Some(Action::Move {
            dir: Dir::Right,
            extend: true
        })
    );
}

#[test]
fn home_and_end_jump_to_board_edges() {
    assert_eq!(
        mac_action(&key("Home")),
        Some(Action::Edge {
            last: false,
            extend: false
        })
    );
    assert_eq!(
        mac_action(&key("End")),
        Some(Action::Edge {
            last: true,
            extend: false
        })
    );
    assert_eq!(
        mac_action(&shift(key("End"))),
        Some(Action::Edge {
            last: true,
            extend: true
        })
    );
}

/// vitest: lib/keymap.test.ts "actionFor in normal mode > switches layers with digits"
#[test]
fn layers_with_digits() {
    assert_eq!(mac_action(&key("0")), Some(Action::Layer(0)));
    assert_eq!(mac_action(&key("9")), Some(Action::Layer(9)));
}

/// vitest: lib/keymap.test.ts "actionFor in normal mode > maps Enter, Escape, Delete and Backspace"
#[test]
fn enter_escape_delete() {
    assert_eq!(mac_action(&key("Enter")), Some(Action::Insert));
    assert_eq!(mac_action(&key("Escape")), Some(Action::Escape));
    assert_eq!(mac_action(&key("Delete")), Some(Action::Clear));
    assert_eq!(mac_action(&key("Backspace")), Some(Action::Clear));
}

/// vitest: lib/keymap.test.ts "actionFor in normal mode > maps command keys"
#[test]
fn command_keys() {
    assert_eq!(mac_action(&meta("k")), Some(Action::Palette));
    assert_eq!(mac_action(&meta("s")), Some(Action::Save));
    assert_eq!(mac_action(&meta("o")), Some(Action::Open));
    assert_eq!(mac_action(&meta("z")), Some(Action::Undo));
    assert_eq!(mac_action(&shift(meta("z"))), Some(Action::Redo));
    assert_eq!(mac_action(&shift(meta("Z"))), Some(Action::Redo));
}

/// vitest: lib/keymap.test.ts "actionFor in normal mode > ignores unknown keys and modified letters"
#[test]
fn ignores_unknown() {
    assert_eq!(mac_action(&key("q")), None);
    assert_eq!(mac_action(&meta("h")), None);
    assert_eq!(mac_action(&alt(key("h"))), None);
    assert_eq!(mac_action(&ctrl("5")), None);
}

/// vitest: lib/keymap.test.ts "actionFor in other modes > text modes leave keys to their inputs"
#[test]
fn text_modes() {
    let a = |mode, k: &str| action_for(mode, &key(k), "MacIntel");
    assert_eq!(a(Mode::Insert, "h"), None);
    assert_eq!(a(Mode::Insert, "Enter"), None);
    assert_eq!(a(Mode::Palette, "Escape"), None);
    assert_eq!(a(Mode::Editor, "x"), None);
}

/// vitest: lib/keymap.test.ts "no letter-key bindings > binds no bare letter, symbol or Tab key"
#[test]
fn no_bare_letters() {
    for letter in ('a'..='z').chain('A'..='Z') {
        assert_eq!(mac_action(&key(&letter.to_string())), None);
    }
    assert_eq!(mac_action(&shift(key(":"))), None);
    assert_eq!(mac_action(&key(" ")), None);
    assert_eq!(mac_action(&key("Tab")), None);
}

/// vitest: lib/keymap.test.ts "no letter-key bindings > binds no Ctrl+R or Cmd+R redo, so redo stays on Z"
#[test]
fn no_r_redo() {
    assert_eq!(action_for(Mode::Normal, &meta("r"), "MacIntel"), None);
    assert_eq!(action_for(Mode::Normal, &ctrl("r"), "Win32"), None);
}

/// vitest: lib/keymap.test.ts "default layout-independent bindings > extends selections and supports conventional clipboard and Delete"
#[test]
fn clipboard_and_delete() {
    assert_eq!(
        mac_action(&shift(key("ArrowLeft"))),
        Some(Action::Move {
            dir: Dir::Left,
            extend: true
        })
    );
    assert_eq!(mac_action(&meta("c")), Some(Action::Copy));
    assert_eq!(mac_action(&meta("v")), Some(Action::Paste));
    assert_eq!(mac_action(&meta("x")), Some(Action::Cut));
    assert_eq!(mac_action(&key("Delete")), Some(Action::Clear));
}

/// vitest: lib/keymap.test.ts "default layout-independent bindings > uses Ctrl shortcuts on Windows and Linux, while leaving AltGr input alone"
#[test]
fn ctrl_shortcuts_other() {
    for p in ["Win32", "Linux x86_64"] {
        let a = |e: &KeyLike| action_for(Mode::Normal, e, p);
        assert_eq!(a(&ctrl("s")), Some(Action::Save));
        assert_eq!(a(&shift(ctrl("z"))), Some(Action::Redo));
        assert_eq!(a(&meta("s")), None);
        assert_eq!(a(&alt(ctrl("s"))), None);
    }
}

/// vitest: lib/keymap.test.ts "zoom shortcuts > maps Cmd (macOS) with =, -, 0 to zoom actions, and Shift+= to zoom in"
#[test]
fn zoom_mac() {
    assert_eq!(mac_action(&meta("=")), Some(Action::ZoomIn));
    assert_eq!(mac_action(&shift(meta("+"))), Some(Action::ZoomIn));
    assert_eq!(mac_action(&meta("-")), Some(Action::ZoomOut));
    assert_eq!(mac_action(&meta("0")), Some(Action::ZoomFit));
}

/// vitest: lib/keymap.test.ts "zoom shortcuts > uses Ctrl on Windows and Linux"
#[test]
fn zoom_other() {
    assert_eq!(
        action_for(Mode::Normal, &ctrl("="), "Win32"),
        Some(Action::ZoomIn)
    );
    assert_eq!(
        action_for(Mode::Normal, &ctrl("0"), "Linux x86_64"),
        Some(Action::ZoomFit)
    );
}

/// vitest: lib/keymap.test.ts "zoom shortcuts > keeps plain digits as layer switches"
#[test]
fn plain_digits() {
    assert_eq!(mac_action(&key("0")), Some(Action::Layer(0)));
}

/// vitest: lib/keymap.test.ts "save as and redo > maps Shift+Cmd+S to Save as and Cmd+S to Save"
#[test]
fn save_as_mac() {
    assert_eq!(mac_action(&shift(meta("s"))), Some(Action::SaveAs));
    assert_eq!(mac_action(&meta("s")), Some(Action::Save));
}

/// vitest: lib/keymap.test.ts "save as and redo > maps Ctrl+Shift+S to Save as on Windows"
#[test]
fn save_as_win() {
    assert_eq!(
        action_for(Mode::Normal, &shift(ctrl("s")), "Win32"),
        Some(Action::SaveAs)
    );
}

/// vitest: lib/keymap.test.ts "save as and redo > maps Shift+Cmd+O to Open from keyboard and Cmd+O to Open on macOS"
#[test]
fn open_keyboard_mac() {
    assert_eq!(mac_action(&shift(meta("O"))), Some(Action::OpenKeyboard));
    assert_eq!(mac_action(&meta("o")), Some(Action::Open));
}

/// vitest: lib/keymap.test.ts "save as and redo > maps Ctrl+Shift+O to Open from keyboard on Windows and Linux"
#[test]
fn open_keyboard_other() {
    for p in ["Win32", "Linux x86_64"] {
        assert_eq!(
            action_for(Mode::Normal, &shift(ctrl("O")), p),
            Some(Action::OpenKeyboard)
        );
    }
}

/// vitest: lib/keymap.test.ts "save as and redo > ignores Cmd+Y on macOS and maps Ctrl+Y to redo on Windows and Linux"
#[test]
fn ctrl_y_redo() {
    assert_eq!(mac_action(&meta("y")), None);
    assert_eq!(
        action_for(Mode::Normal, &ctrl("y"), "Win32"),
        Some(Action::Redo)
    );
    assert_eq!(
        action_for(Mode::Normal, &ctrl("y"), "Linux x86_64"),
        Some(Action::Redo)
    );
}

/// vitest: lib/keymap.test.ts "save as and redo > ignores Ctrl+Alt+Z on Linux"
#[test]
fn ctrl_alt_z_linux() {
    assert_eq!(
        action_for(Mode::Normal, &alt(ctrl("z")), "Linux x86_64"),
        None
    );
}

/// vitest: lib/keycode-hits.test.ts "hitLabel > omits a label that only repeats the code name without its prefix"
#[test]
fn hit_label_omits_repeats() {
    assert_eq!(hit_label("KC_UNDO", "UNDO"), "");
    assert_eq!(
        hit_label("MAGIC_CAPSLOCK_TO_CONTROL", "CAPSLOCK_TO_CONTROL"),
        ""
    );
    assert_eq!(hit_label("KC_A", "A"), "");
}

/// vitest: lib/keycode-hits.test.ts "hitLabel > keeps labels that add meaning"
#[test]
fn hit_label_keeps() {
    assert_eq!(hit_label("KC_NUM_LOCK", "NumLk"), "NumLk");
    assert_eq!(hit_label("KC_KP_MINUS", "Bri-"), "Bri-");
    assert_eq!(hit_label("KC_HASH", "#"), "#");
}

/// vitest: lib/keycode-hits.test.ts "hitLabel > collapses line breaks and treats an empty label as absent"
#[test]
fn hit_label_collapses() {
    assert_eq!(hit_label("KC_LSFT", "Shift\nHold"), "Shift Hold");
    assert_eq!(hit_label("KC_NO", ""), "");
    assert_eq!(hit_label("KC_NO", "  \n "), "");
}

fn is_letter_key(c: &Combo) -> bool {
    c.key.len() == 1 && c.key.as_bytes()[0].is_ascii_alphabetic()
}

/// No binding is a letter without primary, alt or ctrl (shift alone does not count as a modifier).
#[test]
fn no_letter_only_bindings() {
    for entry in SHORTCUTS {
        for p in [Platform::Mac, Platform::Other] {
            for c in entry.combos(p) {
                assert!(
                    !(is_letter_key(c) && !c.primary && !c.alt && !c.ctrl),
                    "letter-only binding {} on {p:?}",
                    entry.id.id()
                );
            }
        }
    }
}

/// No Mac binding uses F1 to F24.
#[test]
fn no_mac_f_keys() {
    for entry in SHORTCUTS {
        for c in entry.mac {
            let digits = c.key.strip_prefix('F').and_then(|n| n.parse::<u32>().ok());
            assert!(
                !digits.is_some_and(|n| (1..=24).contains(&n)),
                "F key in {}",
                entry.id.id()
            );
        }
    }
}

/// Every command id round-trips through `id()` and `from_id()`.
#[test]
fn command_ids_round_trip() {
    let mut seen = HashSet::new();
    for &c in CommandId::ALL {
        assert_eq!(CommandId::from_id(c.id()), Some(c));
        assert!(seen.insert(c.id()), "duplicate id {}", c.id());
    }
    assert_eq!(CommandId::from_id("nope"), None);
}

/// `gpui_keystroke` on real shortcuts.
#[test]
fn gpui_keystrokes() {
    let g = |id: &str, p: Platform, i: usize| gpui_keystroke(&shortcut(cid(id)).combos(p)[i], p);
    assert_eq!(g("openKeyboard", Platform::Mac, 0), "cmd-shift-o");
    assert_eq!(g("openKeyboard", Platform::Other, 0), "ctrl-shift-o");
    assert_eq!(g("nextRegion", Platform::Mac, 0), "ctrl-tab");
    assert_eq!(g("previousRegion", Platform::Mac, 0), "ctrl-shift-tab");
    assert_eq!(g("previousRegion", Platform::Other, 0), "ctrl-shift-tab");
    assert_eq!(g("contextMenu", Platform::Mac, 0), "alt-enter");
    assert_eq!(g("clearKeys", Platform::Mac, 1), "backspace");
    assert_eq!(g("shortcuts", Platform::Mac, 0), "cmd-/");
    assert_eq!(g("zoomOut", Platform::Mac, 0), "cmd--");
    assert_eq!(g("redo", Platform::Other, 1), "ctrl-y");
    let space = Combo {
        key: " ",
        primary: false,
        shift: false,
        alt: false,
        ctrl: false,
    };
    assert_eq!(gpui_keystroke(&space, Platform::Mac), "space");
}
