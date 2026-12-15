//! Vim mode key translation: motions, visual mode and prefixes. No GPUI.

use crate::registry::CommandId;

/// A key press as vim mode sees it. `key` is the GPUI key name ("h", "g", "escape", "left").
pub struct VimKey<'a> {
    /// The GPUI key name.
    pub key: &'a str,
    /// Shift is down.
    pub shift: bool,
    /// Control is down.
    pub ctrl: bool,
    /// Alt (Option) is down.
    pub alt: bool,
    /// Cmd is down.
    pub cmd: bool,
}

/// What the shell does with a key press.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VimOut {
    /// Not a vim key: let it through unchanged.
    Pass,
    /// Swallow the key; nothing else happens (prefix started, prefix cancelled, visual toggled).
    Consumed,
    /// Swallow the key and dispatch this GPUI keystroke instead. `extend` = visual mode is on.
    Keystroke {
        /// The GPUI key name to dispatch.
        key: &'static str,
        /// True when the selection extends.
        extend: bool,
    },
    /// Swallow the key and dispatch this app shortcut instead. `primary` is Cmd on macOS and
    /// Ctrl elsewhere.
    Shortcut {
        /// The GPUI key name to dispatch.
        key: &'static str,
        /// Cmd on macOS, Ctrl elsewhere.
        primary: bool,
        /// Shift.
        shift: bool,
    },
    /// Swallow the key and run this registry command.
    Run(crate::registry::CommandId),
    /// Swallow the key and open the keycode picker.
    OpenPicker,
    /// Swallow the key and move this many layers (wrapping).
    LayerStep(i8),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Prefix {
    G,
    CtrlW,
    D,
    Y,
}

fn sc(key: &'static str, primary: bool, shift: bool) -> VimOut {
    VimOut::Shortcut {
        key,
        primary,
        shift,
    }
}

/// Vim mode prefix and visual state.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Vim {
    prefix: Option<Prefix>,
    visual: bool,
}

impl Vim {
    /// A fresh vim state with no pending prefix and visual mode off.
    pub fn new() -> Self {
        Self::default()
    }

    /// True while visual mode is on.
    pub fn visual(&self) -> bool {
        self.visual
    }

    /// The pending prefix as shown to the user: Some("g"), Some("⌃w"), Some("d"), Some("y"), else None.
    pub fn pending(&self) -> Option<&'static str> {
        match self.prefix {
            Some(Prefix::G) => Some("g"),
            Some(Prefix::CtrlW) => Some("⌃w"),
            Some(Prefix::D) => Some("d"),
            Some(Prefix::Y) => Some("y"),
            None => None,
        }
    }

    /// Clears the prefix and leaves visual mode.
    pub fn reset(&mut self) {
        self.prefix = None;
        self.visual = false;
    }

    /// Translate one key press into a vim outcome.
    pub fn feed(&mut self, k: &VimKey) -> VimOut {
        let upper = k.key.len() == 1 && k.key.bytes().all(|b| b.is_ascii_uppercase());
        let shift = k.shift || upper;
        let lowered = k.key.to_ascii_lowercase();
        let key = lowered.as_str();
        if k.cmd || k.alt {
            self.prefix = None;
            return VimOut::Pass;
        }
        if key == "escape" {
            if self.prefix.is_some() {
                self.prefix = None;
                return VimOut::Consumed;
            }
            // Leaving visual mode passes Escape on, so the app's own Escape clears the selection.
            self.visual = false;
            return VimOut::Pass;
        }
        if self.prefix == Some(Prefix::G) {
            self.prefix = None;
            return match key {
                "g" if !shift && !k.ctrl => VimOut::Keystroke {
                    key: "home",
                    extend: self.visual,
                },
                "t" if !shift && !k.ctrl => VimOut::LayerStep(1),
                "t" if shift && !k.ctrl => VimOut::LayerStep(-1),
                _ => VimOut::Consumed,
            };
        }
        if self.prefix == Some(Prefix::CtrlW) {
            self.prefix = None;
            return match key {
                "w" if !k.ctrl && !shift => VimOut::Run(CommandId::NextRegion),
                "w" if shift && !k.ctrl => VimOut::Run(CommandId::PreviousRegion),
                "w" if k.ctrl && !shift => VimOut::Run(CommandId::NextRegion),
                _ => VimOut::Consumed,
            };
        }
        if self.prefix == Some(Prefix::D) {
            self.prefix = None;
            return match key {
                "d" if !shift && !k.ctrl => sc("x", true, false),
                _ => VimOut::Consumed,
            };
        }
        if self.prefix == Some(Prefix::Y) {
            self.prefix = None;
            return match key {
                "y" if !shift && !k.ctrl => sc("c", true, false),
                _ => VimOut::Consumed,
            };
        }
        if k.ctrl {
            if key == "w" && !shift {
                self.prefix = Some(Prefix::CtrlW);
                return VimOut::Consumed;
            }
            if key == "r" && !shift {
                return sc("z", true, true);
            }
            if key == "d" && !shift {
                return VimOut::Keystroke {
                    key: "pagedown",
                    extend: false,
                };
            }
            if key == "u" && !shift {
                return VimOut::Keystroke {
                    key: "pageup",
                    extend: false,
                };
            }
            return VimOut::Pass;
        }
        match key {
            "h" if !shift => VimOut::Keystroke {
                key: "left",
                extend: self.visual,
            },
            "j" if !shift => VimOut::Keystroke {
                key: "down",
                extend: self.visual,
            },
            "k" if !shift => VimOut::Keystroke {
                key: "up",
                extend: self.visual,
            },
            "l" if !shift => VimOut::Keystroke {
                key: "right",
                extend: self.visual,
            },
            "h" | "j" | "k" | "l" => VimOut::Pass,
            "g" if !shift => {
                self.prefix = Some(Prefix::G);
                VimOut::Consumed
            }
            "g" if shift => VimOut::Keystroke {
                key: "end",
                extend: self.visual,
            },
            "v" if !shift => {
                self.visual = !self.visual;
                VimOut::Consumed
            }
            "x" if !shift => {
                self.visual = false;
                sc("delete", false, false)
            }
            "d" if !shift => {
                if self.visual {
                    self.visual = false;
                    sc("x", true, false)
                } else {
                    self.prefix = Some(Prefix::D);
                    VimOut::Consumed
                }
            }
            "y" if !shift => {
                if self.visual {
                    self.visual = false;
                    sc("c", true, false)
                } else {
                    self.prefix = Some(Prefix::Y);
                    VimOut::Consumed
                }
            }
            "p" => sc("v", true, false),
            "u" if !shift => sc("z", true, false),
            "i" | "a" if !shift => sc("enter", false, false),
            "c" if !shift => {
                self.visual = false;
                VimOut::OpenPicker
            }
            ":" => sc("k", true, false),
            ";" if shift => sc("k", true, false),
            "/" if !shift => sc("f", true, false),
            "?" => sc("/", true, false),
            "/" if shift => sc("/", true, false),
            _ => VimOut::Pass,
        }
    }
}
