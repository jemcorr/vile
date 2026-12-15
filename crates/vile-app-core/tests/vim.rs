use vile_app_core::registry::CommandId;
use vile_app_core::vim::{Vim, VimKey, VimOut};

fn key(name: &str) -> VimKey<'_> {
    VimKey {
        key: name,
        shift: false,
        ctrl: false,
        alt: false,
        cmd: false,
    }
}

fn shift(name: &str) -> VimKey<'_> {
    VimKey {
        shift: true,
        ..key(name)
    }
}

fn ctrl(name: &str) -> VimKey<'_> {
    VimKey {
        ctrl: true,
        ..key(name)
    }
}

fn ctrl_shift(name: &str) -> VimKey<'_> {
    VimKey {
        ctrl: true,
        shift: true,
        ..key(name)
    }
}

fn cmd(name: &str) -> VimKey<'_> {
    VimKey {
        cmd: true,
        ..key(name)
    }
}

fn alt(name: &str) -> VimKey<'_> {
    VimKey {
        alt: true,
        ..key(name)
    }
}

#[test]
fn hjkl_map_to_arrows() {
    let mut v = Vim::new();
    assert_eq!(
        v.feed(&key("h")),
        VimOut::Keystroke {
            key: "left",
            extend: false
        }
    );
    assert_eq!(
        v.feed(&key("j")),
        VimOut::Keystroke {
            key: "down",
            extend: false
        }
    );
    assert_eq!(
        v.feed(&key("k")),
        VimOut::Keystroke {
            key: "up",
            extend: false
        }
    );
    assert_eq!(
        v.feed(&key("l")),
        VimOut::Keystroke {
            key: "right",
            extend: false
        }
    );
}

#[test]
fn shifted_hjkl_pass() {
    let mut v = Vim::new();
    for k in ["H", "J", "K", "L"] {
        assert_eq!(v.feed(&shift(k)), VimOut::Pass);
        assert_eq!(v.feed(&key(k)), VimOut::Pass);
    }
}

#[test]
fn uppercase_g_equals_shift_g() {
    let mut v = Vim::new();
    assert_eq!(
        v.feed(&key("G")),
        VimOut::Keystroke {
            key: "end",
            extend: false
        }
    );
    let mut w = Vim::new();
    assert_eq!(
        w.feed(&shift("g")),
        VimOut::Keystroke {
            key: "end",
            extend: false
        }
    );
}

#[test]
fn gg_goes_home_and_g_prefixes() {
    let mut v = Vim::new();
    assert_eq!(v.feed(&key("g")), VimOut::Consumed);
    assert_eq!(v.pending(), Some("g"));
    assert_eq!(
        v.feed(&key("g")),
        VimOut::Keystroke {
            key: "home",
            extend: false
        }
    );
    assert_eq!(v.pending(), None);
}

#[test]
fn g_moves_layers_and_unknown_clears_the_prefix() {
    let mut v = Vim::new();
    assert_eq!(v.feed(&key("g")), VimOut::Consumed);
    assert_eq!(v.feed(&key("t")), VimOut::LayerStep(1));
    assert_eq!(v.pending(), None);
    assert_eq!(v.feed(&key("g")), VimOut::Consumed);
    assert_eq!(v.feed(&shift("t")), VimOut::LayerStep(-1));
    assert_eq!(v.feed(&key("g")), VimOut::Consumed);
    assert_eq!(v.feed(&key("x")), VimOut::Consumed);
    assert_eq!(v.pending(), None);
    assert_eq!(v.feed(&key("x")), VimOut::Pass);
}

#[test]
fn ctrl_w_region_commands() {
    let mut v = Vim::new();
    assert_eq!(v.feed(&ctrl("w")), VimOut::Consumed);
    assert_eq!(v.pending(), Some("⌃w"));
    assert_eq!(v.feed(&key("w")), VimOut::Run(CommandId::NextRegion));
    assert_eq!(v.pending(), None);
    assert_eq!(v.feed(&ctrl("w")), VimOut::Consumed);
    assert_eq!(v.feed(&shift("w")), VimOut::Run(CommandId::PreviousRegion));
    assert_eq!(v.feed(&ctrl("w")), VimOut::Consumed);
    assert_eq!(v.feed(&ctrl("w")), VimOut::Run(CommandId::NextRegion));
    assert_eq!(v.feed(&ctrl("w")), VimOut::Consumed);
    assert_eq!(v.feed(&key("x")), VimOut::Consumed);
    assert_eq!(v.pending(), None);
    assert_eq!(v.feed(&key("x")), VimOut::Pass);
    assert_eq!(v.feed(&ctrl("x")), VimOut::Pass);
    assert_eq!(v.feed(&ctrl_shift("w")), VimOut::Pass);
}

#[test]
fn visual_mode_toggles_and_extends_hjkl() {
    let mut v = Vim::new();
    assert_eq!(v.feed(&key("v")), VimOut::Consumed);
    assert!(v.visual());
    assert_eq!(
        v.feed(&key("l")),
        VimOut::Keystroke {
            key: "right",
            extend: true
        }
    );
    assert_eq!(v.feed(&ctrl("w")), VimOut::Consumed);
    assert_eq!(v.feed(&key("w")), VimOut::Run(CommandId::NextRegion));
    assert_eq!(v.feed(&key("v")), VimOut::Consumed);
    assert!(!v.visual());
    assert_eq!(v.feed(&shift("v")), VimOut::Pass);
}

#[test]
fn escape_clears_prefix_then_visual_then_passes() {
    let mut v = Vim::new();
    assert_eq!(v.feed(&key("v")), VimOut::Consumed);
    assert!(v.visual());
    assert_eq!(v.feed(&key("g")), VimOut::Consumed);
    assert_eq!(v.pending(), Some("g"));
    assert_eq!(v.feed(&key("escape")), VimOut::Consumed);
    assert_eq!(v.pending(), None);
    assert!(v.visual());
    assert_eq!(v.feed(&key("escape")), VimOut::Pass);
    assert!(!v.visual());
    assert_eq!(v.feed(&key("escape")), VimOut::Pass);
}

#[test]
fn cmd_and_alt_pass_and_clear_the_prefix() {
    let mut v = Vim::new();
    assert_eq!(v.feed(&key("g")), VimOut::Consumed);
    assert_eq!(v.feed(&cmd("g")), VimOut::Pass);
    assert_eq!(v.pending(), None);
    assert_eq!(v.feed(&key("g")), VimOut::Consumed);
    assert_eq!(v.feed(&alt("t")), VimOut::Pass);
    assert_eq!(v.pending(), None);
    assert_eq!(v.feed(&cmd("v")), VimOut::Pass);
    assert!(!v.visual());
}

#[test]
fn reset_clears_prefix_and_visual() {
    let mut v = Vim::new();
    assert_eq!(v.feed(&key("v")), VimOut::Consumed);
    assert_eq!(v.feed(&key("g")), VimOut::Consumed);
    assert!(v.visual());
    assert_eq!(v.pending(), Some("g"));
    v.reset();
    assert!(!v.visual());
    assert_eq!(v.pending(), None);
}
