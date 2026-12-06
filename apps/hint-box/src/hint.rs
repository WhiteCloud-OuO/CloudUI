//! `hint` 图标原型：16 × 16 的圆形提示图标。
//!
//! 绘制顺序：
//!
//! 1. 圆形边框：内外两个圆组成一圈环，内部透明；
//! 2. 字母 `i` 的点（小圆）；
//! 3. 字母 `i` 的竖线（直线）。
//!
//! 边框与竖线固定 1 物理像素宽，点的圆固定 1.3 物理像素直径；它们都按
//! [`SelfDrawingPanelContext::scale`] 从物理像素换算成点，不随图标尺寸放大。
//! 点 / 竖线的位置仍按图标边长等比缩放，所以 16 × 16 是设计尺寸，
//! 放大预览（如 64 × 64）只是位置放大。

use cloud_ui::{NodeId, SelfDrawingPanelContext, SelfDrawingPanelStyle, Theme, View};
use cloud_ui_render::{Color, Element, HitShape, PathCommand};

/// 圆形边框宽度（物理像素）。
const BORDER_WIDTH_PX: f32 = 1.0;

/// `i` 的竖线粗细（物理像素）。
const STEM_WIDTH_PX: f32 = 1.0;

/// `i` 的点的直径（物理像素）。
const DOT_DIAMETER_PX: f32 = 1.3;

/// `hint` 的绘制参数；先集中在这里，后续按需要继续扩展。
#[derive(Debug, Clone, Copy)]
pub(crate) struct HintStyle {
    /// 边框、`i` 的点、`i` 的竖线统一使用的颜色。
    pub shape_color: Color,
}

impl Default for HintStyle {
    fn default() -> Self {
        // 0xFF333333。
        Self {
            shape_color: Color::rgb(0x33, 0x33, 0x33),
        }
    }
}

/// 注册给 `AppLayout` 的自绘构建器。
pub(crate) fn build(view: &mut View, _theme: &Theme, name: &str) -> NodeId {
    let style = HintStyle::default();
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
    let cx = width * 0.5;
    let cy = height * 0.5;
    let outer_radius = diameter * 0.5;
    // 1 物理像素 / 1.3 物理像素换算成点。
    let px = 1.0 / panel.scale().max(0.01);
    let border_width = BORDER_WIDTH_PX * px;
    let inner_radius = (outer_radius - border_width).max(0.0);

    // 1：圆形边框（环），内部保持透明。
    panel.push(Element::Path {
        commands: ring(cx, cy, outer_radius, inner_radius),
        color: style.shape_color,
    });

    // 2：`i` 上面的点。
    // 1 物理像素的图形落在两个像素边界上时会被抗锯齿摊成各 50% 覆盖，看起来比
    // 圆环浅；这里把点和竖线都吸附到物理像素中心 / 边界，保证中心像素被完整覆盖。
    let stem_x = snap_center(cx, px);
    let dot_y = snap_center(cy - diameter * 0.19, px);
    let dot_radius = DOT_DIAMETER_PX * 0.5 * px;
    // 1.3px 的圆覆盖不满整像素，单独画会偏浅；叠两遍让观感与 1px 竖线一致。
    panel.circle(stem_x, dot_y, dot_radius, style.shape_color);
    panel.circle(stem_x, dot_y, dot_radius, style.shape_color);

    // 3：`i` 下面的竖线。
    let stem_top = snap_edge(cy - diameter * 0.03, px);
    let stem_bottom = snap_edge(cy + diameter * 0.28, px);
    panel.line(
        (stem_x, stem_top),
        (stem_x, stem_bottom),
        STEM_WIDTH_PX * px,
        style.shape_color,
    );

    // 整个圆都是命中区域，后续做点击 / 悬停提示时直接用。
    panel.region_shape(
        name.to_owned(),
        HitShape::Circle {
            cx,
            cy,
            radius: outer_radius,
        },
    );
}

/// 把坐标吸附到**物理像素中心**：1px 宽的线 / 点落在像素中心才能完整覆盖整像素。
fn snap_center(value: f32, px: f32) -> f32 {
    (value / px).floor() * px + px * 0.5
}

/// 把坐标吸附到**物理像素边界**：用于线段的起止端。
fn snap_edge(value: f32, px: f32) -> f32 {
    (value / px).round() * px
}

/// 用内外两个反向绕行的圆组成一个圆环路径（`fill-rule: winding` 下中间会空出来）。
fn ring(cx: f32, cy: f32, outer: f32, inner: f32) -> Vec<PathCommand> {
    let mut commands = Vec::with_capacity(12);
    circle_contour(&mut commands, cx, cy, outer, true);
    if inner > 0.0 {
        circle_contour(&mut commands, cx, cy, inner, false);
    }
    commands
}

/// 用四段三次贝塞尔近似的圆；`clockwise` 决定绕行方向。
fn circle_contour(commands: &mut Vec<PathCommand>, cx: f32, cy: f32, radius: f32, clockwise: bool) {
    if radius <= 0.0 {
        return;
    }
    // 四段三次贝塞尔拟合圆的标准控制点系数。
    const KAPPA: f32 = 0.552_284_8;
    let k = radius * KAPPA;
    commands.push(PathCommand::MoveTo(cx + radius, cy));
    if clockwise {
        commands.push(PathCommand::CubicTo(
            cx + radius,
            cy + k,
            cx + k,
            cy + radius,
            cx,
            cy + radius,
        ));
        commands.push(PathCommand::CubicTo(
            cx - k,
            cy + radius,
            cx - radius,
            cy + k,
            cx - radius,
            cy,
        ));
        commands.push(PathCommand::CubicTo(
            cx - radius,
            cy - k,
            cx - k,
            cy - radius,
            cx,
            cy - radius,
        ));
        commands.push(PathCommand::CubicTo(
            cx + k,
            cy - radius,
            cx + radius,
            cy - k,
            cx + radius,
            cy,
        ));
    } else {
        commands.push(PathCommand::CubicTo(
            cx + radius,
            cy - k,
            cx + k,
            cy - radius,
            cx,
            cy - radius,
        ));
        commands.push(PathCommand::CubicTo(
            cx - k,
            cy - radius,
            cx - radius,
            cy - k,
            cx - radius,
            cy,
        ));
        commands.push(PathCommand::CubicTo(
            cx - radius,
            cy + k,
            cx - k,
            cy + radius,
            cx,
            cy + radius,
        ));
        commands.push(PathCommand::CubicTo(
            cx + k,
            cy + radius,
            cx + radius,
            cy + k,
            cx + radius,
            cy,
        ));
    }
    commands.push(PathCommand::Close);
}
