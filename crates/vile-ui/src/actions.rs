//! Key hints, binding lookup and the modal guard. Generic: no vile types, no product text.
//!
//! # Modal guard design
//!
//! While a sheet or dialog is open, a shortcut or a native menu click must not run a command on
//! the document behind it. GPUI has two relevant facts (see `window.rs`,
//! `dispatch_action_on_node_inner`):
//!
//! * A native menu item click does not use key contexts. The platform calls
//!   `App::dispatch_action`, which dispatches the item's action on the focused node of the
//!   active window, exactly as a key binding does. A key context can disable a binding, but it
//!   cannot stop a menu click. So contexts alone cannot meet the requirement.
//! * Dispatch runs a capture phase first: global capture listeners, then the window listeners of
//!   every node from the root down to the focused node. A capture listener that calls
//!   `App::stop_propagation` ends the dispatch. No bubble handler runs, and no `App::on_action`
//!   handler runs either (those run last, in the bubble phase).
//!
//! The guard is therefore a capture listener on the root element of the window
//! ([`ModalGuardExt::modal_guard`]). It is registered per action type, and it asks two
//! callbacks at dispatch time: is a modal open, and is this action on the allowlist. Actions of
//! types that are not guarded (text editing, copy and paste, the sheet's own Escape and confirm
//! actions) are never touched, so the allowlist is "every type you do not guard, plus the values
//! `allow` accepts of a guarded type". The check runs at dispatch time, not at render time, so a
//! click that arrives between a model change and the next frame still sees the current state.

use gpui::{
    Action, App, FocusHandle, Hsla, InteractiveElement, IntoElement, KeyContext, Keystroke,
    OperatingSystem, ParentElement, RenderOnce, Styled, Window, div, px,
};

/// True when the code runs on macOS. The default platform for [`KeyHint`].
pub fn is_mac() -> bool {
    cfg!(target_os = "macos")
}

fn key_label(key: &str, mac: bool) -> String {
    match key {
        "left" => "←".into(),
        "right" => "→".into(),
        "up" => "↑".into(),
        "down" => "↓".into(),
        "-" => "−".into(),
        "enter" if mac => "↩".into(),
        "escape" if mac => "⎋".into(),
        "escape" => "Esc".into(),
        "tab" if mac => "⇥".into(),
        "backspace" if mac => "⌫".into(),
        "delete" if mac => "⌦".into(),
        _ if key.chars().count() == 1 => key.to_uppercase(),
        _ => {
            let mut chars = key.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().chain(chars).collect(),
                None => String::new(),
            }
        }
    }
}

/// The display parts of one GPUI keystroke string, modifiers first: `cmd-shift-s` gives
/// `["⇧", "⌘", "S"]` on macOS (order ⌃⌥⇧⌘) and `["Ctrl", "Shift", "S"]` elsewhere (order
/// Ctrl, Alt, Shift). A string GPUI cannot parse comes back as one part, unchanged.
pub fn keystroke_parts(keystroke: &str, mac: bool) -> Vec<String> {
    let os = if mac {
        OperatingSystem::Mac
    } else {
        OperatingSystem::Linux
    };
    let Ok(k) = Keystroke::parse_with_os(keystroke, os) else {
        return vec![keystroke.to_string()];
    };
    let m = k.modifiers;
    let mut parts: Vec<String> = Vec::new();
    let mut push = |on: bool, mac_text: &str, other_text: &str| {
        if on {
            parts.push(if mac { mac_text } else { other_text }.to_string());
        }
    };
    push(m.function, "fn", "Fn");
    push(m.control, "⌃", "Ctrl");
    push(m.alt, "⌥", "Alt");
    push(m.shift, "⇧", "Shift");
    push(m.platform, "⌘", "Win");
    parts.push(key_label(&k.key, mac));
    parts
}

/// The display text of one keystroke: `⇧⌘S` on macOS, `Ctrl+Shift+S` elsewhere.
pub fn format_keystroke(keystroke: &str, mac: bool) -> String {
    keystroke_parts(keystroke, mac).join(if mac { "" } else { "+" })
}

/// The display text of a chord of keystrokes, separated by a space.
pub fn format_keystrokes<S: AsRef<str>>(keystrokes: &[S], mac: bool) -> String {
    keystrokes
        .iter()
        .map(|k| format_keystroke(k.as_ref(), mac))
        .collect::<Vec<_>>()
        .join(" ")
}

/// A row of key caps for a chord. Takes GPUI keystroke strings such as `["cmd-shift-s"]`; use
/// [`binding_keystrokes`] to get them from the keymap. The strings are never product text.
#[derive(IntoElement)]
pub struct KeyHint {
    keystrokes: Vec<String>,
    mac: bool,
    text: Option<Hsla>,
    border: Option<Hsla>,
}

impl KeyHint {
    /// A hint for a chord. The platform defaults to the current one.
    pub fn new<S: Into<String>>(keystrokes: impl IntoIterator<Item = S>) -> Self {
        Self {
            keystrokes: keystrokes.into_iter().map(Into::into).collect(),
            mac: is_mac(),
            text: None,
            border: None,
        }
    }

    /// Forces macOS glyphs (`true`) or `Ctrl+Shift+...` text (`false`).
    pub fn mac(mut self, mac: bool) -> Self {
        self.mac = mac;
        self
    }

    /// The text colour of the key caps.
    pub fn text_color(mut self, color: Hsla) -> Self {
        self.text = Some(color);
        self
    }

    /// The border colour of the key caps.
    pub fn border_color(mut self, color: Hsla) -> Self {
        self.border = Some(color);
        self
    }

    /// The text this hint shows, for accessibility labels and tests.
    pub fn label(&self) -> String {
        format_keystrokes(&self.keystrokes, self.mac)
    }
}

impl RenderOnce for KeyHint {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let (mac, text, border) = (self.mac, self.text, self.border);
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap_1()
            .children(self.keystrokes.iter().map(|k| {
                let mut cap = div()
                    .px_1()
                    .rounded(px(3.))
                    .border_1()
                    .text_xs()
                    .child(format_keystroke(k, mac));
                if let Some(c) = text {
                    cap = cap.text_color(c);
                }
                if let Some(c) = border {
                    cap = cap.border_color(c);
                }
                cap
            }))
    }
}

fn binding_strings(binding: &gpui::KeyBinding) -> Vec<String> {
    let os = if is_mac() {
        OperatingSystem::Mac
    } else {
        OperatingSystem::Linux
    };
    binding.keystrokes().iter().map(|k| k.unparse(os)).collect()
}

/// The highest-precedence binding of an action in the focused context, as GPUI keystroke strings
/// (feed them to [`KeyHint::new`]). GPUI lets a later binding win, so with several bindings this
/// is the last one added. `None` when no binding applies to the focused context.
pub fn binding_keystrokes(window: &Window, action: &dyn Action) -> Option<Vec<String>> {
    window
        .highest_precedence_binding_for_action(action)
        .map(|b| binding_strings(&b))
}

/// Every binding of an action in the focused context, in the order they were added. The macOS
/// native menu shows the first one.
pub fn all_binding_keystrokes(window: &Window, action: &dyn Action) -> Vec<Vec<String>> {
    window
        .bindings_for_action(action)
        .iter()
        .map(binding_strings)
        .collect()
}

/// Like [`all_binding_keystrokes`], but for the context stack of a focus handle, as if it had
/// focus. Use it for a tooltip on a control that is not focused.
pub fn all_binding_keystrokes_in(
    window: &Window,
    action: &dyn Action,
    focus: &FocusHandle,
) -> Vec<Vec<String>> {
    window
        .bindings_for_action_in(action, focus)
        .iter()
        .map(binding_strings)
        .collect()
}

/// Like [`all_binding_keystrokes`], but for a given key context (for example `"Board"`) instead
/// of the focused one.
pub fn all_binding_keystrokes_in_context(
    window: &Window,
    action: &dyn Action,
    context: &str,
) -> Vec<Vec<String>> {
    let Ok(context) = KeyContext::parse(context) else {
        return Vec::new();
    };
    window
        .bindings_for_action_in_context(action, context)
        .iter()
        .map(binding_strings)
        .collect()
}

/// Adds [`modal_guard`](ModalGuardExt::modal_guard) to elements.
pub trait ModalGuardExt: InteractiveElement + Sized {
    /// Swallows actions of type `A` while `modal_open(cx)` is true, unless `allow(action)` is true.
    /// Put it on the root element of the window, once per guarded action type. See the module
    /// documentation for why this is a capture listener.
    fn modal_guard<A: Action>(
        mut self,
        modal_open: impl Fn(&App) -> bool + 'static,
        allow: impl Fn(&A) -> bool + 'static,
    ) -> Self {
        self.interactivity()
            .capture_action(move |action: &A, _window, cx| {
                if modal_open(cx) && !allow(action) {
                    cx.stop_propagation();
                }
            });
        self
    }
}

impl<T: InteractiveElement + Sized> ModalGuardExt for T {}
