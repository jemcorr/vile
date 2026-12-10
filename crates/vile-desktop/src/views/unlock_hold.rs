//! Reusable unlock hold countdown block, extracted from the Apply sheet for use here and in
//! future confirmation flows (e.g. reboot to bootloader).

use gpui::prelude::FluentBuilder as _;
use gpui::{
    App, FontWeight, InteractiveElement, IntoElement, ParentElement, RenderOnce, Role,
    SharedString, StatefulInteractiveElement, Styled, Window, div, px,
};
use vile_app_core::apply_view::{self, Hold, Run};
use vile_apply::UnlockKey;
use vile_ui::progress::{ProgressBar, ProgressStyle};
use vile_ui::theme::ActiveTheme;

/// Remaining unlock hold seconds, rounded up, or `0` once unlocked / before hold starts.
pub fn seconds_left(run: &Run) -> u64 {
    match (&run.hold, run.hold_started) {
        (Some(hold), Some(started)) if !run.unlocked => {
            let left = hold.timeout_s as f64 - started.elapsed().as_secs_f64();
            left.ceil().max(0.0) as u64
        }
        _ => 0,
    }
}

/// Maps active theme tokens onto a [`ProgressStyle`].
pub fn progress_style(cx: &App) -> ProgressStyle {
    let c = &cx.theme().colors;
    ProgressStyle {
        track: c.control,
        fill: c.accent,
        text: c.text,
        muted: c.text_muted,
        alert: c.danger,
    }
}

/// Prompt, released warning, progress bar and countdown while the user holds the unlock keys.
#[derive(IntoElement)]
pub struct UnlockHoldBlock {
    /// Physical matrix positions to hold (`r{row}c{col}`).
    pub keys: Vec<UnlockKey>,
    /// Human-readable description of those keys from the layout.
    pub text: SharedString,
    /// Polls left reported by firmware.
    pub counter: u8,
    /// Maximum polls before unlock completes.
    pub max: u8,
    /// True when the keys were released mid-hold.
    pub released: bool,
    /// Progress fraction (`0.0..=1.0`).
    pub fraction: f32,
    /// Seconds remaining before unlock times out.
    pub seconds_left: u64,
}

impl UnlockHoldBlock {
    /// Builds an [`UnlockHoldBlock`] from the current [`Run`] and its active [`Hold`].
    pub fn from_run(run: &Run, hold: &Hold) -> Self {
        Self {
            keys: hold.keys.clone(),
            text: hold.text.clone().into(),
            counter: run.counter,
            max: run.max,
            released: run.released,
            fraction: apply_view::unlock_fraction(run) as f32,
            seconds_left: seconds_left(run),
        }
    }
}

impl RenderOnce for UnlockHoldBlock {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = &cx.theme().colors;
        let m = &cx.theme().metrics;
        let keys_text = self
            .keys
            .iter()
            .map(|k| format!("r{}c{}", k.row, k.col))
            .collect::<Vec<_>>()
            .join(" + ");
        let polls = if self.max > 0 {
            format!("{} of {} polls left", self.counter, self.max)
        } else {
            "Waiting for the keys".to_string()
        };
        let style = progress_style(cx);

        div()
            .id("unlock-hold-block")
            .debug_selector(|| "unlock-hold-block".into())
            .role(Role::Alert)
            .flex()
            .flex_col()
            .gap(m.space_1)
            .min_w_0()
            .w_full()
            .child(
                div()
                    .text_size(px(17.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(c.text)
                    .child(format!("Hold {keys_text} now")),
            )
            .child(
                div()
                    .min_w_0()
                    .w_full()
                    .text_color(c.text_muted)
                    .child(format!(
                        "{}. Keep holding until vile says it is unlocked.",
                        self.text
                    )),
            )
            .when(self.released, |d| {
                d.child(
                    div()
                        .id("unlock-released")
                        .debug_selector(|| "unlock-released".into())
                        .text_color(c.danger)
                        .child("The keys were released: hold them again."),
                )
            })
            .child(
                ProgressBar::new(self.fraction)
                    .label("Unlock progress")
                    .style(style),
            )
            .child(
                div()
                    .id("unlock-status")
                    .debug_selector(|| "unlock-status".into())
                    .text_size(m.font_size_sm)
                    .text_color(c.text_muted)
                    .child(format!("{polls} · gives up in {} s", self.seconds_left)),
            )
    }
}
