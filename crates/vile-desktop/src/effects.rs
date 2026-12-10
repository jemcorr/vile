//! Runs the `Effect`s the model returns. Results go back to the model as `Command`s (or the
//! model's `on_device_read` / `on_definition_refreshed`), through `Shell::dispatch` for
//! synchronous answers and `Shell::later` for async ones.
//!
//! Not wired yet, each a no-op until its WP: updates (`RestartToUpdate`, `RequestRestart`,
//! `CheckForUpdates`, `SetAutoUpdates`: no updater in the GPUI app yet, P6), focus on feature slots (P5).

use std::time::Duration;

use gpui::{Context, PathPromptOptions, Window};
use vile_app_core::app::{Command, DeviceReadKind, Effect, FocusTarget};
use vile_app_core::focus::RegionId;
use vile_session::DeviceDto;
use vile_ui::jobs::spawn_job;
use vile_ui::theme::{ActiveTheme, Appearance};

use crate::apply::quit_or_restart_allowed;
use crate::menus;
use crate::views::Shell;

impl Shell {
    /// Runs every effect in order.
    pub fn run_effects(
        &mut self,
        effects: Vec<Effect>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for effect in effects {
            self.run_effect(effect, window, cx);
        }
    }

    fn run_effect(&mut self, effect: Effect, window: &mut Window, cx: &mut Context<Self>) {
        match effect {
            Effect::PickOpenPath { request } => {
                let rx = cx.prompt_for_paths(PathPromptOptions {
                    files: true,
                    directories: false,
                    multiple: false,
                    prompt: None,
                });
                cx.spawn_in(window, async move |this, cx| {
                    let path = rx
                        .await
                        .ok()
                        .and_then(Result::ok)
                        .flatten()
                        .and_then(|p| p.into_iter().next());
                    this.update_in(cx, |s, window, cx| {
                        s.dispatch(Command::OpenPicked { request, path }, window, cx)
                    })
                    .ok();
                })
                .detach();
            }
            Effect::PickSavePath { request, suggested } => {
                let dir = self
                    .model(cx)
                    .view()
                    .and_then(|v| v.path.as_deref())
                    .and_then(|p| std::path::Path::new(p).parent())
                    .map(std::path::Path::to_path_buf)
                    .or_else(|| std::env::var_os("HOME").map(Into::into))
                    .unwrap_or_default();
                let rx = cx.prompt_for_new_path(&dir, Some(&suggested));
                cx.spawn_in(window, async move |this, cx| {
                    let path = rx.await.ok().and_then(Result::ok).flatten();
                    this.update_in(cx, |s, window, cx| {
                        s.dispatch(Command::SavePicked { request, path }, window, cx)
                    })
                    .ok();
                })
                .detach();
            }
            Effect::ExportLayers { request, .. } => {
                let dark = cx.theme().appearance == Appearance::Dark;
                let (export_view, dir, suggested) = {
                    let model = self.model(cx);
                    let dir = model
                        .view()
                        .and_then(|v| v.path.as_deref())
                        .and_then(|p| std::path::Path::new(p).parent())
                        .map(std::path::Path::to_path_buf)
                        .or_else(|| std::env::var_os("HOME").map(Into::into))
                        .unwrap_or_default();
                    let suggested = model
                        .view()
                        .map(crate::export::suggested_filename)
                        .unwrap_or_else(|| "layout-layers.png".into());
                    let built = match model.view() {
                        Some(view) => {
                            crate::export::build_export_view(view, model.settings.board_view, dark)
                        }
                        None => Err("Open a layout first".into()),
                    };
                    (built, dir, suggested)
                };
                match export_view {
                    Err(e) => self.later(cx, move |m| {
                        m.dispatch(Command::Exported {
                            request,
                            result: Err(e),
                        })
                    }),
                    Ok(export_view) => {
                        let rx = cx.prompt_for_new_path(&dir, Some(&suggested));
                        cx.spawn_in(window, async move |this, cx| {
                            let picked = rx.await.ok().and_then(Result::ok).flatten();
                            let Some(path) = picked else {
                                this.update_in(cx, |s, window, cx| {
                                    s.dispatch(
                                        Command::Exported {
                                            request,
                                            result: Ok(None),
                                        },
                                        window,
                                        cx,
                                    )
                                })
                                .ok();
                                return;
                            };
                            let display_path = path.display().to_string();
                            this.update(cx, |_, cx| {
                                spawn_job(
                                    cx,
                                    "vile-export-layers",
                                    move |_, _| {
                                        crate::export::export_to_path(&export_view, &path)
                                            .map(|count| Some((display_path, count)))
                                    },
                                    |_, _: (), _| {},
                                    move |this, result, cx| {
                                        this.later(cx, move |m| {
                                            m.dispatch(Command::Exported { request, result })
                                        })
                                    },
                                );
                            })
                            .ok();
                        })
                        .detach();
                    }
                }
            }
            Effect::ListDevices { request } => {
                spawn_job(
                    cx,
                    "vile-list-devices",
                    |_, _| {
                        vile_device::worker::list()
                            .map(|d| d.iter().map(DeviceDto::from).collect::<Vec<_>>())
                    },
                    |_, _: (), _| {},
                    move |this, result, cx| {
                        this.later(cx, move |m| {
                            m.dispatch(Command::DevicesListed { request, result })
                        })
                    },
                );
            }
            Effect::ReadDevice {
                request,
                path,
                kind,
            } => {
                spawn_job(
                    cx,
                    "vile-read-device",
                    move |_, _| vile_device::worker::read(path),
                    |_, _: (), _| {},
                    move |this, result, cx| {
                        this.later(cx, move |m| {
                            m.on_device_read(request, move |s| {
                                let read = result?;
                                match kind {
                                    DeviceReadKind::Open { .. } => s.open_device_read(read),
                                    DeviceReadKind::Compare => s.compare_device_read(read),
                                }
                            })
                        })
                    },
                );
            }
            Effect::RefreshDefinition { request } => {
                let session = self.model(cx).session();
                let Ok(doc) = session.document().cloned() else {
                    return;
                };
                let cache_dir = session.cache_dir().map(std::path::Path::to_path_buf);
                spawn_job(
                    cx,
                    "vile-refresh-definition",
                    move |_, _| {
                        vile_device::worker::refresh_definition(doc.clone()).map(|c| (c, doc))
                    },
                    |_, _: (), _| {},
                    move |this, result, cx| {
                        this.later(cx, move |m| {
                            m.on_definition_refreshed(request, move |s| {
                                let (cache, doc) = result?;
                                let board = cache.board(&doc)?;
                                if let Some(dir) = cache_dir
                                    && let Err(e) = cache.save(&dir, &doc)
                                {
                                    log::warn!("definition cache not saved: {e}");
                                }
                                s.attach_board(board, cache.macro_capacity)
                            })
                        })
                    },
                );
            }
            Effect::CloseWindow => {
                if quit_or_restart_allowed(cx) {
                    if std::mem::take(&mut self.quitting) {
                        cx.quit();
                    } else {
                        window.remove_window();
                    }
                }
            }
            Effect::RestartToUpdate { .. }
            | Effect::RequestRestart
            | Effect::CheckForUpdates { .. }
            | Effect::SetAutoUpdates(_) => {}
            Effect::FindKeycode => {
                let picker = self.picker.clone();
                picker.update(cx, |p, cx| p.find_keycode(window, cx));
            }
            Effect::OpenBasicPicker => {
                let picker = self.picker.clone();
                picker.update(cx, |p, cx| p.open_basic(window, cx));
            }
            Effect::RevealKey(id) => {
                // The board may be the one dispatching (arrows): reveal after it returns.
                let board = self.board.downgrade();
                cx.defer(move |cx| {
                    board.update(cx, |b, cx| b.reveal(&id, cx)).ok();
                });
            }
            Effect::StartTimer { timer, ms } => {
                self.timers.retain(|(t, _)| *t != timer);
                let task = cx.spawn_in(window, async move |this, cx| {
                    cx.background_executor()
                        .timer(Duration::from_millis(ms))
                        .await;
                    this.update_in(cx, |s, window, cx| {
                        s.timers.retain(|(t, _)| *t != timer);
                        s.dispatch(Command::TimerFired(timer), window, cx)
                    })
                    .ok();
                });
                self.timers.push((timer, task));
            }
            Effect::CancelTimer(timer) => self.timers.retain(|(t, _)| *t != timer),
            Effect::Focus(target) => match target {
                FocusTarget::Region(r) => {
                    let panel = self.model(cx).ui.panel;
                    let entry = match r {
                        RegionId::Picker => Some(self.picker.read(cx).entry_focus()),
                        RegionId::Inspector => Some(self.inspector.read(cx).entry_focus()),
                        RegionId::Slots => self.workspaces.read(cx).slots_entry_focus(panel, cx),
                        RegionId::Editor => self.workspaces.read(cx).editor_entry_focus(cx),
                        RegionId::Workspaces => Some(self.active_workspace_focus(cx)),
                        _ => None,
                    };
                    self.regions.focus_region(r, entry.as_ref(), window, cx);
                }
                FocusTarget::Key(_) => {
                    // Closing a modal sheet in `sync_overlays` restores prior focus; defer so the
                    // board wins after the overlay closes.
                    let regions = self.regions.clone();
                    window.defer(cx, move |window, cx| {
                        regions.focus_region(RegionId::Board, None, window, cx);
                    });
                }
                FocusTarget::ReviewPrimary => {
                    // The sheet opens in `sync_overlays`, after the effects: focus then.
                    let this = cx.entity().downgrade();
                    window.defer(cx, move |window, cx| {
                        this.update(cx, |s, cx| s.changes.focus_save(window, cx))
                            .ok();
                    });
                }
                FocusTarget::Slot { panel, index } => {
                    let workspaces = self.workspaces.clone();
                    window.defer(cx, move |window, cx| {
                        workspaces.update(cx, |w, cx| w.focus_slot(panel, index, window, cx));
                    });
                }
            },
            Effect::SaveSettings => {
                let settings = self.model(cx).settings.clone();
                vile_ui::theme::set_mode(cx, ui_theme_mode(settings.theme));
                if let Some(path) = &self.settings_path
                    && let Err(e) = vile_app_core::settings::save(path, &settings)
                {
                    log::error!("settings not saved to {}: {e}", path.display());
                }
            }
            Effect::RefreshMenu => refresh_menus(self.model(cx), cx),
        }
    }
}

/// The `vile-ui` theme mode of a core theme mode.
pub fn ui_theme_mode(mode: vile_app_core::settings::ThemeMode) -> vile_ui::theme::ThemeMode {
    use vile_app_core::settings::ThemeMode as M;
    use vile_ui::theme::ThemeMode as U;
    match mode {
        M::System => U::System,
        M::Light => U::Light,
        M::Dark => U::Dark,
    }
}

/// Rebuilds the native menu bar from the model's enabled, checked and blocked state.
pub fn refresh_menus(model: &vile_app_core::app::AppModel, cx: &gpui::App) {
    cx.set_menus(menus::build_menus(
        menus::current_platform(),
        |id| model.menu_enabled(id) && crate::views::palette::update_reason(id).is_empty(),
        |id| model.menu_checked(id),
        model.menu_blocked(),
    ));
}
