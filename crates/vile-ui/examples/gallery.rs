//! Widget gallery: every vile-ui system on one scrollable page.
//!
//! Run with `cargo run -p vile-ui --example gallery`.

mod gallery_view;

use gpui::prelude::*;
use gpui::{Bounds, WindowBounds, WindowOptions, px, size};
use gpui_platform::application;
use vile_ui::controls::Assets;
use vile_ui::text_input;
use vile_ui::theme::{self, ThemeMode};

use gallery_view::{Gallery, themes};

fn main() {
    #[cfg(target_os = "macos")]
    if let Some(dir) = std::env::args().skip_while(|a| a != "--screenshots").nth(1) {
        gallery_view::write_screenshots(std::path::Path::new(&dir));
        return;
    }
    application().with_assets(Assets).run(|cx| {
        text_input::bind_keys(cx);
        let (light, dark) = themes();
        theme::init(cx, light, dark, ThemeMode::System);
        let bounds = Bounds::centered(None, size(px(1000.), px(800.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            },
            |window, cx| {
                theme::observe_window(window, cx);
                cx.new(|cx| Gallery::new(None, window, cx))
            },
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}
