//! `hint box` 复合控件：`hint` 图标 + 悬停时淡入的提示辅助窗口。
//!
//! 状态机只有三种：没有窗口、淡入 / 淡出中、完全显示。
//! 指针进入 `hint` 的圆形区域就创建辅助窗口并从 0 淡入；离开后从当前不透明度
//! 淡出，220ms 结束时销毁窗口。

use std::time::{Duration, Instant};

use cloud_ui::{AppEvent, Context, WindowId};
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::UI::WindowsAndMessaging::{
    SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SetWindowPos,
};

use crate::hint_popup;

/// 自绘 `hint` 的命中区域名（与 `hint.rs` 里登记的名字一致）。
const HINT_REGION: &str = "hint";

/// 淡入 / 淡出时长。
const FADE_DURATION: Duration = Duration::from_millis(220);

/// 辅助窗口与 hint 之间的屏幕间隙（物理像素）。
const POPUP_GAP: i32 = 6;

/// 一次淡入 / 淡出。
#[derive(Debug, Clone, Copy)]
struct Fade {
    started: Instant,
    from: f32,
    to: f32,
}

/// 当前辅助窗口。
struct Tooltip {
    window: WindowId,
    opacity: f32,
    fade: Option<Fade>,
}

impl Tooltip {
    /// 正在前往的目标不透明度；完全显示时为 1.0。
    fn target(&self) -> f32 {
        self.fade.map_or(self.opacity, |fade| fade.to)
    }
}

/// 复合控件状态；由主窗口的 `Application` 持有。
pub(crate) struct HintBox {
    pointer: Option<(f32, f32)>,
    tooltip: Option<Tooltip>,
}

impl HintBox {
    pub(crate) fn new() -> Self {
        Self {
            pointer: None,
            tooltip: None,
        }
    }

    /// 记录指针位置。
    pub(crate) fn handle(&mut self, event: &AppEvent) {
        match event {
            AppEvent::MouseMoved { x, y } => self.pointer = Some((*x, *y)),
            AppEvent::MouseLeft => self.pointer = None,
            _ => {}
        }
    }

    /// 每帧推进：判断悬停、创建 / 关闭辅助窗口、更新不透明度。
    pub(crate) fn update(&mut self, ctx: &Context) {
        let hovered = self
            .pointer
            .is_some_and(|(x, y)| pointer_in_hint(ctx, x, y));
        if hovered {
            if self.tooltip.is_none() {
                self.open(ctx);
            } else if self
                .tooltip
                .as_ref()
                .is_some_and(|tooltip| tooltip.target() <= 0.0)
            {
                self.start_fade(1.0);
            }
        } else if self
            .tooltip
            .as_ref()
            .is_some_and(|tooltip| tooltip.target() > 0.0)
        {
            self.start_fade(0.0);
        }
        self.advance();
    }

    /// 还有窗口动画时，主窗口用 `Document.animating` 让窗口壳继续出帧。
    pub(crate) fn animating(&self) -> bool {
        self.tooltip
            .as_ref()
            .is_some_and(|tooltip| tooltip.fade.is_some())
    }

    fn open(&mut self, ctx: &Context) {
        let Some(window) = ctx.open_window(
            hint_popup::options(),
            hint_popup::HintPopup::new(hint_popup::HINT_TEXT),
        ) else {
            return;
        };
        place_popup(ctx, window);
        window.set_opacity(0.0);
        self.tooltip = Some(Tooltip {
            window,
            opacity: 0.0,
            fade: Some(Fade {
                started: Instant::now(),
                from: 0.0,
                to: 1.0,
            }),
        });
    }

    fn start_fade(&mut self, to: f32) {
        if let Some(tooltip) = &mut self.tooltip {
            tooltip.fade = Some(Fade {
                started: Instant::now(),
                from: tooltip.opacity,
                to,
            });
        }
    }

    fn advance(&mut self) {
        let mut close = false;
        if let Some(tooltip) = &mut self.tooltip
            && let Some(fade) = tooltip.fade
        {
            let elapsed = fade.started.elapsed().as_secs_f32();
            let t = (elapsed / FADE_DURATION.as_secs_f32()).min(1.0);
            let opacity = fade.from + (fade.to - fade.from) * t;
            tooltip.opacity = opacity;
            tooltip.window.set_opacity(opacity);
            if t >= 1.0 {
                tooltip.fade = None;
                close = fade.to <= 0.0;
            }
        }
        if close && let Some(tooltip) = self.tooltip.take() {
            tooltip.window.close();
        }
    }
}

/// 把辅助窗口摆到 hint 正下方；位置按屏幕物理像素计算。
fn place_popup(ctx: &Context, window: WindowId) {
    let Some((left, top, _width, height)) = ctx.region_screen_rect(HINT_REGION) else {
        return;
    };
    let margin = window.shadow_margin().unwrap_or(0);
    let hwnd = HWND(window.raw() as *mut core::ffi::c_void);
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            None,
            left - margin,
            top + height + POPUP_GAP - margin,
            0,
            0,
            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}

/// 指针（客户区点）是否落在 `hint` 的圆形命中区域里。
fn pointer_in_hint(ctx: &Context, x: f32, y: f32) -> bool {
    let Some((left, top, width, height)) = ctx.region_screen_rect(HINT_REGION) else {
        return false;
    };
    let scale = ctx.dpi() as f32 / 96.0;
    let margin = ctx.shadow_margin();
    let mut origin = POINT {
        x: margin,
        y: margin,
    };
    unsafe {
        let _ = ClientToScreen(ctx.hwnd(), &mut origin);
    }
    let screen_x = origin.x + (x * scale).round() as i32;
    let screen_y = origin.y + (y * scale).round() as i32;
    let radius = width.min(height) as f32 * 0.5;
    let cx = left as f32 + width as f32 * 0.5;
    let cy = top as f32 + height as f32 * 0.5;
    let dx = screen_x as f32 - cx;
    let dy = screen_y as f32 - cy;
    dx * dx + dy * dy <= radius * radius
}
