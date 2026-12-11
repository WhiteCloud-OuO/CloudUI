//! 窗口高度动画的状态机。
//!
//! 高度由每帧的文档高度驱动：分层窗口每次贴图都会按位图尺寸调整窗口大小，
//! 所以只要让文档高度按时间变化，窗口就会从 1 点长到目标高度（或缩回去）。

use std::time::{Duration, Instant};

use cloud_ui::{AppEvent, AppLayout, Application, Context, Theme, View};
use cloud_ui_render::Document;

/// 目标客户区高度（点）。
const TARGET_HEIGHT: f32 = 420.0;
/// 出现动画时长。
const GROW: Duration = Duration::from_millis(320);
/// 收起动画时长。
const SHRINK: Duration = Duration::from_millis(240);
/// 重播时在 1 点高度停留的时间。
const HOLD: Duration = Duration::from_millis(600);
/// 收起后的高度（点）。
const COLLAPSED_HEIGHT: f32 = 1.0;

/// 窗口高度的当前阶段。
#[derive(Clone, Copy)]
enum Phase {
    /// 还没出第一帧：下一帧开始出现动画，保证窗口第一次贴图时高度就是 1。
    Pending,
    /// 第一帧已经以 1 点贴出去；再等一帧才开始计时，避免首帧耗时导致一上来就跳一大段。
    GrowStart,
    /// 从 `from` 长到目标高度。
    Growing { started: Instant, from: f32 },
    /// 停在目标高度。
    Resting,
    /// 从 `from` 缩到 1 点；`then_close` 为真时缩完直接销毁。
    Shrinking {
        started: Instant,
        from: f32,
        then_close: bool,
    },
    /// 停在 1 点，等 `until` 后重新长出来。
    Collapsed { until: Instant },
}

pub(crate) struct App {
    layout: AppLayout,
    phase: Phase,
    height: f32,
}

impl App {
    pub(crate) fn new(layout: AppLayout) -> Self {
        Self {
            layout,
            phase: Phase::Pending,
            height: COLLAPSED_HEIGHT,
        }
    }

    fn animating(&self) -> bool {
        !matches!(self.phase, Phase::Resting)
    }

    /// 推进到这一帧的高度。
    fn advance(&mut self, ctx: &Context) {
        let now = Instant::now();
        self.phase = match self.phase {
            Phase::Pending => {
                self.height = COLLAPSED_HEIGHT;
                Phase::GrowStart
            }
            Phase::GrowStart => {
                self.height = COLLAPSED_HEIGHT;
                Phase::Growing {
                    started: now,
                    from: COLLAPSED_HEIGHT,
                }
            }
            Phase::Growing { started, from } => {
                let t = progress(now, started, GROW);
                self.height = lerp(from, TARGET_HEIGHT, ease_out_cubic(t));
                if t >= 1.0 { Phase::Resting } else { self.phase }
            }
            Phase::Resting => {
                self.height = TARGET_HEIGHT;
                Phase::Resting
            }
            Phase::Shrinking {
                started,
                from,
                then_close,
            } => {
                let t = progress(now, started, SHRINK);
                self.height = lerp(from, COLLAPSED_HEIGHT, ease_in_out_cubic(t));
                if t < 1.0 {
                    self.phase
                } else if then_close {
                    ctx.close();
                    Phase::Resting
                } else {
                    Phase::Collapsed { until: now + HOLD }
                }
            }
            Phase::Collapsed { until } => {
                self.height = COLLAPSED_HEIGHT;
                if now >= until {
                    Phase::Growing {
                        started: now,
                        from: COLLAPSED_HEIGHT,
                    }
                } else {
                    self.phase
                }
            }
        };
    }

    fn start_shrink(&mut self, then_close: bool) {
        if matches!(self.phase, Phase::Resting) {
            self.phase = Phase::Shrinking {
                started: Instant::now(),
                from: self.height,
                then_close,
            };
        }
    }

    fn start_grow(&mut self) {
        if matches!(self.phase, Phase::Collapsed { .. }) {
            self.phase = Phase::Growing {
                started: Instant::now(),
                from: COLLAPSED_HEIGHT,
            };
        }
    }

    /// 销毁标记：已经收起就直接关，展开状态先播收起动画。
    fn request_close(&mut self, ctx: &Context) {
        match self.phase {
            Phase::Collapsed { .. } => ctx.close(),
            Phase::Resting => self.start_shrink(true),
            _ => {}
        }
    }

    fn phase_text(&self) -> &'static str {
        match self.phase {
            Phase::Pending | Phase::GrowStart | Phase::Growing { .. } => "出现动画（1 → 目标高度）",
            Phase::Resting => "停留",
            Phase::Shrinking {
                then_close: true, ..
            } => "收起动画（→ 1 后销毁）",
            Phase::Shrinking { .. } => "收起动画（→ 1）",
            Phase::Collapsed { .. } => "已收起（按任意键展开）",
        }
    }
}

impl Application for App {
    fn update(&mut self, ctx: &mut Context) {
        let mut close = false;
        let mut replay = false;
        let mut expand = false;
        for event in ctx.events() {
            match event {
                AppEvent::Key { vk, pressed: true } => {
                    if *vk == 0x1B {
                        close = true;
                    } else {
                        expand = true;
                    }
                }
                AppEvent::RegionClicked(name) => match name.as_str() {
                    "anim-close" => close = true,
                    "anim-replay" => replay = true,
                    _ => {}
                },
                _ => {}
            }
        }
        if close {
            self.request_close(ctx);
        } else if replay {
            self.start_shrink(false);
        } else if expand {
            self.start_grow();
        }
        self.advance(ctx);
    }

    fn view(&mut self, ctx: &Context) -> Document {
        let theme = Theme::default();
        let (width, _) = ctx.size();
        let width = if width.is_finite() && width > 1.0 {
            width
        } else {
            360.0
        };
        let height = self.height.max(COLLAPSED_HEIGHT);
        let data = serde_json::json!({
            "height_text": format!("{height:.0} 点"),
            "phase_text": self.phase_text(),
        });
        let mut view = View::new(width, height);
        view.set_dpi(ctx.dpi());
        self.layout.build(&mut view, &theme, &data, false);
        let mut document = view.build_with_shaper(ctx);
        document.animating = self.animating();
        document
    }
}

fn progress(now: Instant, started: Instant, duration: Duration) -> f32 {
    let total = duration.as_secs_f32().max(f32::EPSILON);
    (now.saturating_duration_since(started).as_secs_f32() / total).clamp(0.0, 1.0)
}

fn lerp(from: f32, to: f32, t: f32) -> f32 {
    from + (to - from) * t
}

fn ease_out_cubic(t: f32) -> f32 {
    1.0 - (1.0 - t).powi(3)
}

fn ease_in_out_cubic(t: f32) -> f32 {
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
    }
}
