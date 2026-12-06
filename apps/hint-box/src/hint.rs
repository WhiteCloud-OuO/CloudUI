//! `hint` 图标原型：16 × 16 的圆形提示图标。
//!
//! 绘制顺序：
//!
//! 1. 圆形边框（外圈整圆，颜色 `border`）；
//! 2. 圆形区域（内圈，半径扣掉边框宽度，颜色 `area`）；
//! 3. 字母 `i` 的点（小圆，颜色 `icon`）；
//! 4. 字母 `i` 的竖线（直线，颜色 `icon`）。
//!
//! 所有尺寸按面板实际边长相对 16 点等比缩放，所以 16 × 16 是设计尺寸，
//! 放大预览（如 64 × 64）用的是同一套绘制逻辑。

use cloud_ui::{NodeId, SelfDrawingPanelContext, SelfDrawingPanelStyle, Theme, View};
use cloud_ui_render::{Color, HitShape};

/// 设计基准尺寸（点）。
pub(crate) const HINT_SIZE: f32 = 16.0;

/// `hint` 的绘制参数；先集中在这里，后续按需要继续扩展。
#[derive(Debug, Clone, Copy)]
pub(crate) struct HintStyle {
    /// 圆形区域底色。
    pub area: Color,

    /// 圆形边框颜色。
    pub border: Color,

    /// 圆形边框宽度（设计尺寸下的点）。
    pub border_width: f32,

    /// `i` 的点和竖线颜色。
    pub icon: Color,

    /// `i` 的点半径（设计尺寸下的点）。
    pub dot_radius: f32,

    /// `i` 的竖线粗细（设计尺寸下的点）。
    pub stem_thickness: f32,
}

impl HintStyle {
    pub(crate) fn from_theme(theme: &Theme) -> Self {
        Self {
            area: theme.surface,
            border: theme.border,
            border_width: 1.0,
            icon: theme.text,
            dot_radius: 1.5,
            stem_thickness: 1.5,
        }
    }
}

/// 注册给 `AppLayout` 的自绘构建器。
pub(crate) fn build(view: &mut View, theme: &Theme, name: &str) -> NodeId {
    let style = HintStyle::from_theme(theme);
    let name = name.to_owned();
    view.self_drawing_panel(
        name.clone(),
        SelfDrawingPanelStyle::default(),
        move |panel| {
            draw(panel, &name, style);
        },
    )
}

/// 在面板局部坐标里画一个 `hint`；`name` 同时用作圆形命中区域的名字。
pub(crate) fn draw(panel: &mut SelfDrawingPanelContext<'_>, name: &str, style: HintStyle) {
    let width = panel.width();
    let height = panel.height();
    let diameter = width.min(height);
    if diameter <= 0.0 {
        return;
    }
    let scale = diameter / HINT_SIZE;
    let cx = width * 0.5;
    let cy = height * 0.5;
    let radius = diameter * 0.5;

    // 1 / 2：圆形边框 + 圆形区域。先铺边框整圆，再用区域色压出内圈。
    let border_width = (style.border_width * scale).clamp(0.0, radius * 0.5);
    panel.circle(cx, cy, radius, style.border);
    panel.circle(cx, cy, (radius - border_width).max(0.0), style.area);

    // 3：`i` 上面的点。
    let dot_radius = (style.dot_radius * scale).min(radius * 0.35);
    panel.circle(cx, cy - diameter * 0.19, dot_radius, style.icon);

    // 4：`i` 下面的竖线。
    let stem_top = cy - diameter * 0.03;
    let stem_bottom = cy + diameter * 0.28;
    panel.line(
        (cx, stem_top),
        (cx, stem_bottom),
        style.stem_thickness * scale,
        style.icon,
    );

    // 整个圆都是命中区域，后续做点击 / 悬停提示时直接用。
    panel.region_shape(name.to_owned(), HitShape::Circle { cx, cy, radius });
}
