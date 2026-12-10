//! App-wide actions, key bindings, the write guard on quit and close, paths and tracing.

use std::path::PathBuf;
use std::sync::OnceLock;

use gpui::{App, KeyBinding, Window, actions};

use crate::apply::{self, Notice, Writes, quit_or_restart_allowed};

actions!(
    vile,
    [
        /// Quit the app (held while a keyboard write runs).
        Quit,
        /// Restart the app (held while a keyboard write runs).
        Restart,
        /// Close the apply sheet.
        Close,
        /// Approve the write in the apply sheet.
        Approve,
        /// Open the apply sheet on the open layout (the spike's direct path; P4 replaces it).
        WriteToKeyboard
    ]
);

/// The `navigator.platform`-like string the core registry reads.
pub const PLATFORM: &str = if cfg!(target_os = "macos") {
    "MacIntel"
} else {
    "Linux x86_64"
};

/// The app bundle's identifier; its data lives under this name.
pub const BUNDLE_ID: &str = "com.eduardocorrea.vile";

/// The app data directory (`~/Library/Application Support/com.eduardocorrea.vile` on
/// macOS, `$XDG_DATA_HOME/com.eduardocorrea.vile` or `~/.local/share/com.eduardocorrea.vile` elsewhere).
pub fn data_dir() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    if cfg!(target_os = "macos") {
        return home.map(|h| h.join("Library/Application Support").join(BUNDLE_ID));
    }
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| home.map(|h| h.join(".local/share")))
        .map(|d| d.join(BUNDLE_ID))
}

/// Command-line arguments: `vile-app [--smoke] [--screenshots <dir>] [file.vil] [trace-file]`.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Args {
    /// Quit after the first frame.
    pub smoke: bool,
    /// Render review screenshots into this directory and exit.
    pub screenshots: Option<PathBuf>,
    /// The layout to open.
    pub file: Option<PathBuf>,
    /// Append startup trace lines here.
    pub trace: Option<PathBuf>,
}

impl Args {
    /// Parses `args` (without the program name).
    pub fn parse(args: impl IntoIterator<Item = std::ffi::OsString>) -> Args {
        let mut out = Args::default();
        let mut positional = Vec::new();
        let mut it = args.into_iter();
        while let Some(a) = it.next() {
            match a.to_str() {
                Some("--smoke") => out.smoke = true,
                Some("--screenshots") => out.screenshots = it.next().map(PathBuf::from),
                _ => positional.push(PathBuf::from(a)),
            }
        }
        let mut positional = positional.into_iter();
        out.file = positional.next();
        out.trace = positional.next();
        out
    }
}

static TRACE: OnceLock<Option<PathBuf>> = OnceLock::new();

/// Sets the trace file once. Later calls do nothing.
pub fn set_trace(path: Option<PathBuf>) {
    let _ = TRACE.set(path);
}

/// Startup trace for the launch benchmark: appends "<label> <epoch ms>" to the trace file,
/// when one was given.
pub fn trace(label: &str) {
    use std::io::Write;
    let Some(Some(path)) = TRACE.get() else {
        return;
    };
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs_f64() * 1000.0)
        .unwrap_or(0.0);
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = writeln!(f, "{label} {ms:.1}");
    }
}

/// Bindings that are not registry shortcuts: the apply sheet's keys and the spike's direct
/// write shortcut. Registry shortcuts come from [`crate::menus::bindings`].
pub fn keymap() -> Vec<KeyBinding> {
    vec![
        KeyBinding::new("cmd-shift-k", WriteToKeyboard, None),
        KeyBinding::new("cmd-enter", Approve, Some("ApplySheet")),
        KeyBinding::new("escape", Close, Some("ApplySheet")),
    ]
}

/// The window close button refuses while a keyboard write runs.
pub fn guard_window(window: &mut Window, cx: &App) {
    window.on_window_should_close(cx, |_, cx| quit_or_restart_allowed(cx));
}

/// Quit and Restart refuse while a keyboard write runs. Terminations GPUI
/// cannot cancel (Dock Quit, logout) wait for the write instead.
pub fn install_guards(cx: &mut App) {
    cx.set_global(Writes::default());
    cx.set_global(Notice::default());
    cx.on_action(|_: &Quit, cx| {
        if quit_or_restart_allowed(cx) && !crate::views::shell::request_close_active(true, cx) {
            cx.quit();
        }
    });
    cx.on_action(|_: &Restart, cx| {
        if quit_or_restart_allowed(cx) {
            cx.restart();
        }
    });
    let guard = cx.global::<Writes>().0.clone();
    // GPUI awaits the returned future for only 200 ms, so the wait blocks
    // here, before the future is built. The worker thread does not need the
    // main thread, so the write finishes meanwhile.
    cx.on_app_quit(move |_| {
        if !apply::wait_for_writes(&guard, apply::TERMINATE_WAIT) {
            log::error!(
                "quit after {:?} with a keyboard write running",
                apply::TERMINATE_WAIT
            );
        }
        async {}
    })
    .detach();
}

#[cfg(test)]
mod quit_guard_tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use gpui::{Context, Empty, IntoElement, Render, SharedString, TestAppContext};
    use vile_app_core::guards::WRITE_RUNNING_TEXT;

    use super::*;

    struct Blank;
    impl Render for Blank {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            Empty
        }
    }

    fn notice(cx: &TestAppContext) -> Option<SharedString> {
        cx.read_global::<Notice, _>(|n, _| n.0.clone())
    }

    #[gpui::test]
    fn write_holds_quit_close_and_restart(cx: &mut TestAppContext) {
        cx.update(install_guards);
        let restarts = Rc::new(Cell::new(0));
        let counter = restarts.clone();
        cx.update(|cx| {
            cx.on_app_restart(move |_| counter.set(counter.get() + 1))
                .detach()
        });
        let window = cx.add_window(|window, cx| {
            guard_window(window, cx);
            Blank
        });
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);

        let token = vcx.read_global::<Writes, _>(|w, _| w.0.begin());
        vcx.dispatch_action(Quit);
        assert_eq!(
            vcx.read_global::<Notice, _>(|n, _| n.0.clone()).as_deref(),
            Some(WRITE_RUNNING_TEXT)
        );
        vcx.dispatch_action(Restart);
        assert_eq!(restarts.get(), 0, "restart ran during a write");
        assert!(!vcx.simulate_close(), "window closed during a write");
        assert!(cx.windows().contains(&window.into()));

        drop(token);
        cx.update(|cx| cx.set_global(Notice::default()));
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        vcx.dispatch_action(Quit);
        assert_eq!(notice(cx), None, "quit refused with no write running");
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        vcx.dispatch_action(Restart);
        assert_eq!(restarts.get(), 1, "restart did not reach the platform");
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        assert!(vcx.simulate_close(), "window refused to close when idle");
    }

    #[test]
    fn terminate_wait_returns_when_the_write_ends() {
        let guard = vile_app_core::guards::WriteGuard::new();
        let token = guard.begin();
        assert!(!apply::wait_for_writes(
            &guard,
            std::time::Duration::from_millis(100)
        ));
        let t = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(100));
            drop(token);
        });
        assert!(apply::wait_for_writes(
            &guard,
            std::time::Duration::from_secs(5)
        ));
        t.join().unwrap();
    }

    #[test]
    fn args_parse_flags_and_positionals() {
        let a = Args::parse(
            ["--smoke", "x.vil", "--screenshots", "out", "t.txt"]
                .into_iter()
                .map(Into::into),
        );
        assert!(a.smoke);
        assert_eq!(a.screenshots, Some(PathBuf::from("out")));
        assert_eq!(a.file, Some(PathBuf::from("x.vil")));
        assert_eq!(a.trace, Some(PathBuf::from("t.txt")));
    }
}
