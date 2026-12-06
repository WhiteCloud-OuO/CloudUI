//! 按钮滑轨：一组文字按钮 + 一个选中滑块。
//!
//! 绘制顺序：外层圆角边框 → 内部填充 → 文本项目 → 滑块 → 选中文本。
//! 文本项目按 `list` 均分在主轴方向；单击某一项切换选中项，拖动不改变选中。

use cloud_ui_core::{Node, NodeId, NodeKind, Rect, SizeSpec};
use cloud_ui_render::{Color, Element, FontSlot, HitShape, Region};

use super::View;

/// 按钮滑轨样式。
#[derive(Debug, Clone)]
pub struct ButtonSlideRailStyle {
    /// 要显示的文字项目；顺序就是点击后的下标顺序。
    pub list: Vec<String>,

    /// 当前选中项；越界时夹到最后一项。
    pub selected: usize,

    /// `true` = 纵向（左侧导航）；`false` = 横向。
    pub vertical: bool,

    /// 纵向总宽；横向由项目尺寸自动计算。
    pub width: f32,

    /// 横向总高；纵向由项目尺寸自动计算。
    pub height: f32,

    /// 主轴方向每个项目的尺寸（纵向是高度，横向是宽度）。
    pub item_size: f32,

    /// 外框与项目之间的留白。
    pub padding: f32,

    /// 相邻项目之间的间距。
    pub gap: f32,

    /// 外框圆角。
    pub radius: f32,

    /// 外框颜色。
    pub border: Color,

    /// 外框线宽。
    pub border_width: f32,

    /// 内部填充色。
    pub background: Color,

    /// 选中滑块颜色；建议带透明度，避免完全盖住文字。
    pub thumb: Color,

    /// 滑块相对项目矩形的内缩。
    pub thumb_inset: f32,

    /// 文本字号。
    pub text_size: f32,

    /// 普通项目文字色。
    pub text_color: Color,

    /// 选中项目文字色（滑块之后重绘）。
    pub selected_text_color: Color,
}

impl Default for ButtonSlideRailStyle {
    fn default() -> Self {
        Self {
            list: Vec::new(),
            selected: 0,
            vertical: true,
            width: 220.0,
            height: 40.0,
            item_size: 42.0,
            padding: 4.0,
            gap: 2.0,
            radius: 12.0,
            border: Color::rgb(70, 70, 82),
            border_width: 1.0,
            background: Color::rgb(40, 40, 50),
            thumb: Color::rgba(48, 108, 220, 90),
            thumb_inset: 3.0,
            text_size: 14.0,
            text_color: Color::rgb(190, 190, 200),
            selected_text_color: Color::rgb(245, 245, 250),
        }
    }
}

impl ButtonSlideRailStyle {
    /// 按项目数和朝向计算控件外框尺寸。
    pub fn total_size(&self) -> (f32, f32) {
        let count = self.list.len().max(1) as f32;
        let main = self.item_size * count + self.gap * (count - 1.0) + self.padding * 2.0;
        if self.vertical {
            (self.width.max(1.0), main.max(1.0))
        } else {
            (main.max(1.0), self.height.max(1.0))
        }
    }
}

impl View {
    /// 一组可点击的文字项目；选中项由调用方每帧写入 `style.selected`。
    pub fn button_slide_rail(
        &mut self,
        name: impl Into<String>,
        mut style: ButtonSlideRailStyle,
    ) -> NodeId {
        let (width, height) = style.total_size();
        style.width = width;
        style.height = height;
        let mut node = Node::new(NodeKind::Control);
        node.width = SizeSpec::Fixed(width);
        node.height = SizeSpec::Fixed(height);
        self.push(
            node,
            super::Widget::ButtonSlideRail {
                name: name.into(),
                style,
            },
        )
    }
}

/// 绘制按钮滑轨并登记每个项目的点击区域。
#[allow(clippy::too_many_arguments)]
pub(super) fn add(
    elements: &mut Vec<Element>,
    regions: &mut Vec<Region>,
    rect: Rect,
    drawn: (f32, f32),
    clip: Option<Rect>,
    name: &str,
    style: &ButtonSlideRailStyle,
    measure: &mut dyn FnMut(&str, FontSlot, f32) -> (f32, f32),
) {
    let x = rect.x;
    let y = rect.y;
    let width = rect.width.max(1.0);
    let height = rect.height.max(1.0);
    let radius = style.radius.min(width.min(height) / 2.0).max(0.0);

    // 外层边框 + 内部填充。
    elements.push(Element::Rect {
        x,
        y,
        width,
        height,
        radius,
        color: style.border,
    });
    let border = style.border_width.max(0.0).min(width.min(height) / 2.0);
    let inner_x = x + border;
    let inner_y = y + border;
    let inner_width = (width - border * 2.0).max(0.0);
    let inner_height = (height - border * 2.0).max(0.0);
    let inner_radius = (radius - border).max(0.0);
    elements.push(Element::Rect {
        x: inner_x,
        y: inner_y,
        width: inner_width,
        height: inner_height,
        radius: inner_radius,
        color: style.background,
    });

    let count = style.list.len();
    if count == 0 {
        return;
    }

    let inset = border + style.padding.max(0.0);
    let content_x = x + inset;
    let content_y = y + inset;
    let content_width = (width - inset * 2.0).max(0.0);
    let content_height = (height - inset * 2.0).max(0.0);
    let gap = style.gap.max(0.0);
    let total_gap = gap * (count.saturating_sub(1)) as f32;
    let item_main = if style.vertical {
        (content_height - total_gap) / count as f32
    } else {
        (content_width - total_gap) / count as f32
    }
    .max(1.0);
    let item_radius = inner_radius.min(item_main / 2.0).max(0.0);
    let mut items = Vec::with_capacity(count);
    for (index, text) in style.list.iter().enumerate() {
        let item = if style.vertical {
            Rect::new(
                content_x,
                content_y + index as f32 * (item_main + gap),
                content_width,
                item_main,
            )
        } else {
            Rect::new(
                content_x + index as f32 * (item_main + gap),
                content_y,
                item_main,
                content_height,
            )
        };
        let (text_width, text_height) = measure(text, FontSlot::Candidate, style.text_size);
        let text_x = item.x + (item.width - text_width) / 2.0;
        let text_y = item.y + (item.height - text_height) / 2.0;
        elements.push(Element::Text {
            x: text_x,
            y: text_y,
            text: text.clone(),
            size: style.text_size,
            slot: FontSlot::Candidate,
            family: None,
            ligatures: false,
            color: style.text_color,
            italic: false,
        });

        let shape = HitShape::RoundRect {
            x: item.x,
            y: item.y,
            width: item.width,
            height: item.height,
            radius: item_radius,
        };
        let shape = super::shift_shape(shape, drawn);
        if let Some(shape) = super::clip_shape(shape, clip) {
            let mut region = Region::new(format!("{name}.button_slide_rail.{index}"), shape, false);
            region.handlers.push((
                "button_slide_rail_index".to_owned(),
                format!("{name}\u{1f}{index}"),
            ));
            regions.push(region);
        }
        items.push((item, text_x, text_y, text));
    }

    // 滑块画在文字之上；选中文字随后再画一次，保证实心滑块下仍可读。
    let selected = style.selected.min(count - 1);
    let (item, text_x, text_y, text) = &items[selected];
    let inset = style
        .thumb_inset
        .max(0.0)
        .min(item.width.min(item.height) / 2.0);
    elements.push(Element::Rect {
        x: item.x + inset,
        y: item.y + inset,
        width: (item.width - inset * 2.0).max(0.0),
        height: (item.height - inset * 2.0).max(0.0),
        radius: (item_radius - inset).max(0.0),
        color: style.thumb,
    });
    elements.push(Element::Text {
        x: *text_x,
        y: *text_y,
        text: (*text).clone(),
        size: style.text_size,
        slot: FontSlot::Candidate,
        family: None,
        ligatures: false,
        color: style.selected_text_color,
        italic: false,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn total_size_follows_item_count() {
        let style = ButtonSlideRailStyle {
            list: vec!["甲".to_owned(), "乙".to_owned(), "丙".to_owned()],
            item_size: 40.0,
            gap: 4.0,
            padding: 4.0,
            width: 200.0,
            ..ButtonSlideRailStyle::default()
        };
        assert_eq!(style.total_size(), (200.0, 136.0));
    }

    #[test]
    fn every_item_gets_a_region_with_its_index() {
        let mut view = View::new(220.0, 160.0);
        view.button_slide_rail(
            "nav",
            ButtonSlideRailStyle {
                list: vec!["甲".to_owned(), "乙".to_owned(), "丙".to_owned()],
                selected: 1,
                ..ButtonSlideRailStyle::default()
            },
        );
        let document =
            view.build(|text, _slot, size| (text.chars().count() as f32 * size * 0.5, size));
        let names: Vec<&str> = document
            .regions
            .iter()
            .map(|region| region.name.as_str())
            .collect();
        assert_eq!(
            names,
            [
                "nav.button_slide_rail.0",
                "nav.button_slide_rail.1",
                "nav.button_slide_rail.2"
            ]
        );
        assert_eq!(
            document.regions[1].handlers,
            [(
                "button_slide_rail_index".to_owned(),
                "nav\u{1f}1".to_owned()
            )]
        );
        assert!(document.elements.iter().any(|element| matches!(
            element,
            Element::Rect { color, .. } if *color == ButtonSlideRailStyle::default().thumb
        )));
    }
}
