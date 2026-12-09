//! `vile-app`: start-up only. See the `vile_desktop` library for everything else.
//!
//! `vile-app [--smoke] [--screenshots <dir>] [file.vil] [trace-file]`

use std::time::Instant;

use gpui::{App, Bounds, WindowBounds, WindowOptions, prelude::*, px, size};
use gpui_platform::application;
use vile_app_core::app::AppModel;
use vile_desktop::startup::{self, Args, PLATFORM, trace};
use vile_desktop::views::Shell;
use vile_desktop::{apply, effects, menus, theme};
use vile_session::Session;
use vile_ui::controls::Assets;
use vile_ui::text_input;

fn main() {
    let args = Args::parse(std::env::args_os().skip(1));
    startup::set_trace(args.trace.clone());
    trace("main");
    env_logger::init();
    if let Some(dir) = &args.screenshots {
        #[cfg(feature = "screenshots")]
        {
            vile_desktop::screenshots::write(dir);
            return;
        }
        #[cfg(not(feature = "screenshots"))]
        {
            eprintln!(
                "--screenshots {}: build with `--features screenshots`",
                dir.display()
            );
            std::process::exit(2);
        }
    }
    // P0 scope: always the simulator. Real HID selection (VILE_REAL_HID, release builds) lands in WP4.1; remove this comment then.
    apply::install_simulator();
    let started = Instant::now();

    let data_dir = startup::data_dir();
    if let Some(dir) = &data_dir
        && let Err(e) = std::fs::create_dir_all(dir)
    {
        log::error!("app data dir {}: {e}", dir.display());
    }
    let settings_path = data_dir.as_ref().map(|d| d.join("settings.json"));
    let settings = settings_path
        .as_deref()
        .map(vile_app_core::settings::load)
        .unwrap_or_default();

    let mut session = Session::new();
    if let Some(dir) = &data_dir {
        session.set_cache_dir(dir.join("definitions"));
    }
    if let Some(path) = &args.file
        && let Err(e) = session.open_path(path)
    {
        eprintln!("open {}: {e}", path.display());
        std::process::exit(1);
    }
    let model = AppModel::with_session(session, PLATFORM, settings.clone());
    log::info!("model ready after {:?}", started.elapsed());
    trace("doc_ready");

    let smoke = args.smoke;
    application().with_assets(Assets).run(move |cx: &mut App| {
        trace("launched");
        text_input::bind_keys(cx);
        let (light, dark) = theme::themes();
        vile_ui::theme::init(cx, light, dark, effects::ui_theme_mode(settings.theme));
        cx.bind_keys(startup::keymap());
        startup::install_guards(cx);
        let platform = menus::current_platform();
        cx.bind_keys(menus::bindings(platform, |_| true, cx));
        menus::install_handlers(cx);
        effects::refresh_menus(&model, cx);
        let bounds = Bounds::centered(None, size(px(1100.), px(760.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            },
            move |window, cx| {
                vile_ui::theme::observe_window(window, cx);
                cx.new(|cx| {
                    let mut shell = Shell::new(model, window, cx);
                    shell.settings_path = settings_path;
                    shell.smoke = smoke;
                    shell.start(window, cx);
                    shell
                })
            },
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}
