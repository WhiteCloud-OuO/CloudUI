//! `hint box` 复合控件：`hint` 图标 + 悬停时淡入的提示辅助窗口。
//!
//! 状态机只有三种：没有窗口、淡入 / 淡出中、完全显示。
//! 指针进入 `hint` 的圆形区域就创建辅助窗口并从 0 淡入；离开后从当前不透明度
//! 淡出，220ms 结束时销毁窗口。

use std::time::{Duration, Instant};

use cloud_ui::{AppEvent, Context, WindowId, monitor};
use windows::Win32::Foundation::{HWND, POINT, RECT};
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
    /// 最近一次摆到的窗口左上角（屏幕物理像素）；用来避免每帧重复 `SetWindowPos`。
    position: Option<(i32, i32)>,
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
        self.reposition(ctx);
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
        let position = popup_position(ctx, window);
        if let Some((x, y)) = position {
            set_window_position(window, x, y);
        }
        window.set_opacity(0.0);
        self.tooltip = Some(Tooltip {
            window,
            opacity: 0.0,
            fade: Some(Fade {
                started: Instant::now(),
                from: 0.0,
                to: 1.0,
            }),
            position,
        });
    }

    /// 窗口移动 / 尺寸变化后重新贴到 hint 旁边；位置没变就不动窗口。
    fn reposition(&mut self, ctx: &Context) {
        let Some(tooltip) = &mut self.tooltip else {
            return;
        };
        let Some(position) = popup_position(ctx, tooltip.window) else {
            return;
        };
        if tooltip.position == Some(position) {
            return;
        }
        set_window_position(tooltip.window, position.0, position.1);
        tooltip.position = Some(position);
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

/// 把辅助窗口摆到 hint 正下方；空间不够时翻到上方，最后夹进显示器工作区。
/// 坐标都是屏幕物理像素；返回值是窗口左上角（已扣掉阴影留白）。
fn popup_position(ctx: &Context, window: WindowId) -> Option<(i32, i32)> {
    let (left, top, width, height) = ctx.region_screen_rect(HINT_REGION)?;
    let scale = ctx.dpi() as f32 / 96.0;
    let (popup_width, popup_height) = hint_popup::content_size();
    let popup_width = (popup_width * scale).round() as i32;
    let popup_height = (popup_height * scale).round() as i32;
    let work = monitor::work_area_near_rect(RECT {
        left,
        top,
        right: left + width,
        bottom: top + height,
    });
    let (x, y) = clamp_popup(
        (left, top, width, height),
        (popup_width, popup_height),
        POPUP_GAP,
        (work.left, work.top, work.right, work.bottom),
    );
    let margin = window.shadow_margin().unwrap_or(0);
    Some((x - margin, y - margin))
}

/// 计算辅助窗口内容左上角：优先放 hint 下方，放不下翻到上方，再夹进工作区。
fn clamp_popup(
    hint: (i32, i32, i32, i32),
    popup: (i32, i32),
    gap: i32,
    work: (i32, i32, i32, i32),
) -> (i32, i32) {
    let (left, top, _width, height) = hint;
    let (popup_width, popup_height) = popup;
    let (work_left, work_top, work_right, work_bottom) = work;
    let max_x = (work_right - popup_width).max(work_left);
    let max_y = (work_bottom - popup_height).max(work_top);
    let x = left.clamp(work_left, max_x);
    let below = top + height + gap;
    let mut y = below;
    if below + popup_height > work_bottom {
        let above = top - gap - popup_height;
        y = if above >= work_top { above } else { max_y };
    }
    (x, y.clamp(work_top, max_y))
}

fn set_window_position(window: WindowId, x: i32, y: i32) {
    let hwnd = HWND(window.raw() as *mut core::ffi::c_void);
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            None,
            x,
            y,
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

#[cfg(test)]
mod tests {
    use super::clamp_popup;

    const WORK: (i32, i32, i32, i32) = (0, 0, 1920, 1080);

    #[test]
    fn popup_stays_below_when_there_is_room() {
        assert_eq!(
            clamp_popup((100, 50, 17, 17), (240, 72), 6, WORK),
            (100, 73)
        );
    }

    #[test]
    fn popup_flips_above_near_the_bottom_edge() {
        assert_eq!(
            clamp_popup((100, 1000, 17, 17), (240, 72), 6, WORK),
            (100, 922)
        );
    }

    #[test]
    fn popup_clamps_to_the_right_edge() {
        assert_eq!(
            clamp_popup((1800, 100, 17, 17), (240, 72), 6, WORK),
            (1680, 123)
        );
    }

    #[test]
    fn popup_clamps_to_the_left_edge() {
        assert_eq!(
            clamp_popup((-100, 100, 17, 17), (240, 72), 6, WORK),
            (0, 123)
        );
    }

    #[test]
    fn popup_stays_inside_when_neither_side_fits() {
        assert_eq!(
            clamp_popup((100, 5, 17, 1000), (240, 72), 6, WORK),
            (100, 1008)
        );
    }
}
