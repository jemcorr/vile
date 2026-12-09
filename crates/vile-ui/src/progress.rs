//! Progress indicators: bar, step list and countdown. Plain data in, no
//! product text; every string comes from the caller.

use std::time::Duration;

use gpui::{
    App, Hsla, InteractiveElement, IntoElement, ParentElement, RenderOnce, Role, SharedString,
    StatefulInteractiveElement, Styled, Window, div, px, relative,
};

/// Colours shared by the progress elements.
#[derive(Clone, Copy, Debug)]
pub struct ProgressStyle {
    pub track: Hsla,
    pub fill: Hsla,
    pub text: Hsla,
    pub muted: Hsla,
    pub alert: Hsla,
}

impl Default for ProgressStyle {
    fn default() -> Self {
        let g = |l: f32| Hsla {
            h: 0.,
            s: 0.,
            l,
            a: 1.,
        };
        Self {
            track: g(0.25),
            fill: Hsla {
                h: 0.6,
                s: 0.8,
                l: 0.6,
                a: 1.,
            },
            text: g(0.9),
            muted: g(0.6),
            alert: Hsla {
                h: 0.,
                s: 0.8,
                l: 0.6,
                a: 1.,
            },
        }
    }
}

/// A horizontal bar. `fraction` is clamped to 0..=1.
#[derive(IntoElement)]
pub struct ProgressBar {
    pub fraction: f32,
    pub label: Option<SharedString>,
    pub style: ProgressStyle,
}

impl ProgressBar {
    pub fn new(fraction: f32) -> Self {
        Self {
            fraction,
            label: None,
            style: ProgressStyle::default(),
        }
    }

    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub fn style(mut self, style: ProgressStyle) -> Self {
        self.style = style;
        self
    }

    /// The fraction after clamping; NaN counts as 0.
    pub fn clamped(&self) -> f32 {
        if self.fraction.is_nan() {
            0.
        } else {
            self.fraction.clamp(0., 1.)
        }
    }
}

impl RenderOnce for ProgressBar {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let f = self.clamped();
        let mut bar = div()
            .id("vile-progress-bar")
            .role(Role::ProgressIndicator)
            .h(px(6.))
            .w_full()
            .rounded_full()
            .bg(self.style.track)
            .child(
                div()
                    .h_full()
                    .rounded_full()
                    .bg(self.style.fill)
                    .w(relative(f)),
            );
        if let Some(label) = &self.label {
            bar = bar.aria_label(label.clone());
        }
        let mut col = div().flex().flex_col().gap_1().w_full();
        if let Some(label) = self.label {
            col = col.child(div().text_xs().text_color(self.style.muted).child(label));
        }
        col.child(bar)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepState {
    Pending,
    Running,
    Done,
    Failed,
}

#[derive(Clone, Debug)]
pub struct Step {
    pub label: SharedString,
    pub state: StepState,
    pub detail: Option<SharedString>,
}

impl Step {
    pub fn new(label: impl Into<SharedString>, state: StepState) -> Self {
        Self {
            label: label.into(),
            state,
            detail: None,
        }
    }

    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(detail.into());
        self
    }
}

/// A vertical list of steps with state markers.
#[derive(IntoElement)]
pub struct StepList {
    pub steps: Vec<Step>,
    pub style: ProgressStyle,
}

impl StepList {
    pub fn new(steps: Vec<Step>) -> Self {
        Self {
            steps,
            style: ProgressStyle::default(),
        }
    }

    pub fn style(mut self, style: ProgressStyle) -> Self {
        self.style = style;
        self
    }
}

fn marker(state: StepState) -> &'static str {
    match state {
        StepState::Pending => "\u{2022} ",
        StepState::Running => "\u{25B8} ",
        StepState::Done => "\u{2713} ",
        StepState::Failed => "\u{2717} ",
    }
}

impl RenderOnce for StepList {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let style = self.style;
        div()
            .id("vile-step-list")
            .role(Role::List)
            .flex()
            .flex_col()
            .gap_1()
            .children(self.steps.into_iter().enumerate().map(move |(i, step)| {
                let color = match step.state {
                    StepState::Failed => style.alert,
                    StepState::Done | StepState::Pending => style.muted,
                    StepState::Running => style.text,
                };
                let mut body = div().flex_1().flex().flex_col().child(step.label);
                if let Some(detail) = step.detail {
                    body = body.child(div().text_xs().text_color(style.muted).child(detail));
                }
                div()
                    .id(("vile-step", i))
                    .role(Role::ListItem)
                    .flex()
                    .gap_1()
                    .text_color(color)
                    .child(marker(step.state))
                    .child(body)
            }))
    }
}

/// Remaining time as `m:ss`, rounded up to whole seconds.
pub fn format_remaining(remaining: Duration) -> String {
    let secs = remaining.as_secs() + u64::from(remaining.subsec_nanos() > 0);
    format!("{}:{:02}", secs / 60, secs % 60)
}

/// A labelled time remaining.
#[derive(IntoElement)]
pub struct Countdown {
    pub remaining: Duration,
    pub label: SharedString,
    pub style: ProgressStyle,
}

impl Countdown {
    pub fn new(remaining: Duration, label: impl Into<SharedString>) -> Self {
        Self {
            remaining,
            label: label.into(),
            style: ProgressStyle::default(),
        }
    }

    pub fn style(mut self, style: ProgressStyle) -> Self {
        self.style = style;
        self
    }
}

impl RenderOnce for Countdown {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        div()
            .id("vile-countdown")
            .role(Role::Timer)
            .aria_label(self.label.clone())
            .flex()
            .gap_2()
            .items_baseline()
            .child(div().text_color(self.style.muted).child(self.label))
            .child(
                div()
                    .text_lg()
                    .text_color(self.style.text)
                    .child(format_remaining(self.remaining)),
            )
    }
}
