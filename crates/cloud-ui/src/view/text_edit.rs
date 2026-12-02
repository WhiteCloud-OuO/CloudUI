//! 单行 / 多行文本编辑框：`View` 里的外观参数。
//!
//! 文字本身由窗口层的 windowless RichEdit 宿主绘制与编辑（见 `cloud_ui::text_edit`）；
//! 这里只生成 [`cloud_ui_render::Element::TextEdit`] / [`cloud_ui_render::Element::TextBox`]，
//! 宿主按 `region_name` 与它对齐。文本内容仍由应用保存，输入变化通过 `AppEvent::TextChanged` 交回。

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use cloud_ui_core::Rect;
use cloud_ui_render::{
    Color, Element, FontSlot, SvgAlign, TextBox as TextBoxElement, TextBoxScroll,
    TextEdit as TextEditElement,
};
use cloud_ui_text::{Editor, LayoutStyle, TextLayout};

/// 自绘编辑框在窗口里的几何与最近一次布局，供 `AppLayout` 做点击命中。
#[derive(Debug, Default)]
pub struct TextGeometry {
    /// 控件外框（窗口坐标）。
    pub rect: Cell<Rect>,
    /// 文字内容区（窗口坐标）。
    pub content: Cell<Rect>,
    /// 最近一次布局；点击时用 `hit_test`。
    pub layout: RefCell<Option<TextLayout>>,
}

impl TextGeometry {
    /// 窗口坐标 → 内容区局部坐标；点在编辑框外时为 `None`。
    pub fn content_position(&self, point: (f32, f32)) -> Option<(f32, f32)> {
        let rect = self.content.get();
        if point.0 >= rect.x
            && point.0 < rect.x + rect.width
            && point.1 >= rect.y
            && point.1 < rect.y + rect.height
        {
            Some((point.0 - rect.x, point.1 - rect.y))
        } else {
            None
        }
    }

    /// 把点夹进内容区再换算成内容坐标；点击 / 拖选越出内边距时仍然定位到最近的光标位置。
    pub fn clamped_content_position(&self, point: (f32, f32)) -> Option<(f32, f32)> {
        let rect = self.content.get();
        if rect.width <= 0.0 || rect.height <= 0.0 {
            return None;
        }
        Some((
            point.0.clamp(rect.x, rect.x + rect.width) - rect.x,
            point.1.clamp(rect.y, rect.y + rect.height) - rect.y,
        ))
    }
}

/// 文本编辑框的绘制参数（点）。
#[derive(Debug, Clone)]
pub struct TextEditStyle {
    pub height: f32,
    pub radius: f32,

    /// 内部填充；`None` = 透明。
    pub fill: Option<Color>,

    /// 边框颜色；`None` = 渲染器缺省边框色。
    pub border: Option<Color>,

    pub border_width: f32,

    /// 正文颜色；`None` = 主题正文色。
    pub text_color: Option<Color>,

    /// 选区背景；`None` = 主题高亮色。
    pub selection_background: Option<Color>,

    /// 选区文字颜色；`None` = 主题高亮文字色。
    pub selection_color: Option<Color>,

    /// 插入符颜色；`None` = 正文颜色。
    pub caret_color: Option<Color>,

    pub size: f32,
    pub font: FontSlot,
    pub read_only: bool,

    /// 只允许数字、最左侧负号与最多一个小数点；只对单行 `text_edit` 生效。
    ///
    /// 打开后不建 TSF / 输入法上下文；粘贴与程序赋值会先 trim，整段不合法时保持原文本。
    pub numeric_mode: bool,

    /// 只允许 0-9 数字且数值落在范围内（含端点）；`Some` 时优先于 `numeric_mode`，只对单行生效。
    pub integer_range: Option<(u32, u32)>,

    /// 自动换行；多行编辑框设为 `false` 时内容超宽会出现底部水平滚动条。
    pub auto_line_wrap: bool,
}

impl Default for TextEditStyle {
    fn default() -> Self {
        Self {
            height: 34.0,
            radius: 8.0,
            fill: Some(Color::rgb(24, 24, 30)),
            border: Some(Color::rgb(58, 58, 70)),
            border_width: 1.0,
            text_color: Some(Color::rgb(236, 236, 242)),
            selection_background: None,
            selection_color: None,
            caret_color: None,
            size: 14.0,
            font: FontSlot::Candidate,
            read_only: false,
            numeric_mode: false,
            integer_range: None,
            auto_line_wrap: true,
        }
    }
}

impl TextEditStyle {
    /// 固定高度 / 圆角的快捷构造。
    pub fn with_height(height: f32) -> Self {
        Self {
            height,
            ..Self::default()
        }
    }
}

pub(crate) fn measure(
    style: &TextEditStyle,
    constraints: cloud_ui_core::Constraints,
) -> cloud_ui_core::Size {
    cloud_ui_core::Size::new(
        constraints.max_width,
        style.height.min(constraints.max_height),
    )
}

/// 自绘单行编辑框：背景、边框、选区、文字、光标全部写成文档元素。
#[allow(clippy::too_many_arguments)]
pub(crate) fn add_self_drawn<F>(
    elements: &mut Vec<Element>,
    rect: cloud_ui_core::Rect,
    local: cloud_ui_core::Rect,
    editor: &Rc<RefCell<Editor>>,
    geometry: &TextGeometry,
    style: &TextEditStyle,
    multiline: bool,
    focused: bool,
    caret_visible: bool,
    measure: &mut F,
) where
    F: FnMut(&str, FontSlot, f32) -> (f32, f32),
{
    let border = style.border.unwrap_or(Color::rgb(62, 62, 72));
    let fill = style.fill.unwrap_or(Color::rgb(24, 24, 30));
    let text_color = style.text_color.unwrap_or(Color::rgb(230, 230, 235));
    let selection = style
        .selection_background
        .unwrap_or(Color::rgba(80, 120, 220, 140));
    let caret_color = style.caret_color.unwrap_or(text_color);
    let width = style.border_width.max(0.0).min(local.width * 0.5);
    let inner = cloud_ui_core::Rect::new(
        local.x + width + 2.0,
        local.y + width,
        (local.width - width * 2.0 - 4.0).max(1.0),
        (local.height - width * 2.0).max(1.0),
    );
    elements.push(Element::Rect {
        x: local.x,
        y: local.y,
        width: local.width,
        height: local.height,
        radius: style.radius,
        color: border,
    });
    elements.push(Element::Rect {
        x: inner.x,
        y: inner.y,
        width: inner.width,
        height: inner.height,
        radius: (style.radius - width).max(0.0),
        color: fill,
    });

    let editor = editor.borrow();
    let display = editor.display_text();
    let line_height = style.size * 1.35;
    let layout = cloud_ui_text::layout(
        &editor,
        LayoutStyle {
            width: inner.width,
            wrap: multiline && style.auto_line_wrap,
            line_height,
        },
        |text| measure(text, style.font, style.size).0,
    );
    geometry.rect.set(rect);
    geometry.content.set(cloud_ui_core::Rect::new(
        rect.x + inner.x - local.x,
        rect.y + inner.y - local.y,
        inner.width,
        inner.height,
    ));
    *geometry.layout.borrow_mut() = Some(layout.clone());
    let top = if multiline {
        inner.y
    } else {
        inner.y + ((inner.height - line_height) * 0.5).max(0.0)
    };
    let mut children = Vec::new();
    for rect in &layout.selection {
        children.push(Element::Rect {
            x: rect.x,
            y: top - inner.y + rect.y,
            width: rect.width,
            height: rect.height,
            radius: 0.0,
            color: selection,
        });
    }
    for line in &layout.lines {
        let text = display[line.start..line.end].to_owned();
        if text.is_empty() {
            continue;
        }
        children.push(Element::Text {
            x: 0.0,
            y: top - inner.y + line.y,
            text,
            size: style.size,
            slot: style.font,
            color: text_color,
            italic: false,
        });
    }
    let mut caret_x = layout.caret.x;
    if let Some(preedit) = editor.preedit() {
        let y = top - inner.y + layout.caret.y;
        let width = measure(&preedit.text, style.font, style.size).0;
        children.push(Element::Text {
            x: caret_x,
            y,
            text: preedit.text.clone(),
            size: style.size,
            slot: style.font,
            color: text_color,
            italic: false,
        });
        children.push(Element::Line {
            from: (caret_x, y + layout.caret.height - 1.5),
            to: (caret_x + width, y + layout.caret.height - 1.5),
            thickness: 1.0,
            color: text_color,
        });
        caret_x += width;
    }
    if focused && caret_visible {
        children.push(Element::Rect {
            x: caret_x,
            y: top - inner.y + layout.caret.y,
            width: 1.5,
            height: layout.caret.height,
            radius: 0.0,
            color: caret_color,
        });
    }
    elements.push(Element::SelfDrawingPanel(
        cloud_ui_render::SelfDrawingPanel {
            x: inner.x,
            y: inner.y,
            width: inner.width,
            height: inner.height,
            clip: true,
            opacity: 255,
            draw: Vec::new(),
            children,
            regions: Vec::new(),
        },
    ));
}

pub fn build(
    elements: &mut Vec<Element>,
    rect: cloud_ui_core::Rect,
    name: &str,
    text: &str,
    style: &TextEditStyle,
) {
    elements.push(Element::TextEdit(TextEditElement {
        x: rect.x,
        y: rect.y,
        width: rect.width,
        height: rect.height,
        radius: style.radius,
        fill: style.fill,
        border: style.border,
        border_width: style.border_width,
        border_width_fixed: true,
        svg: None,
        svg_size: (0.0, 0.0),
        svg_align: SvgAlign::Left,
        svg_tint: None,
        selection_background: style.selection_background,
        selection_color: style.selection_color,
        caret_color: style.caret_color,
        text_color: style.text_color,
        read_only: style.read_only,
        numeric_mode: style.numeric_mode,
        integer_range: style.integer_range,
        deselect_on_blur: true,
        passkey: false,
        font_name: None,
        font_flag: 0,
        handlers: Vec::new(),
        text: text.to_owned(),
        font: style.font,
        size: Some(style.size),
        region_name: name.to_owned(),
    }));
}

pub(crate) fn build_box(
    elements: &mut Vec<Element>,
    rect: cloud_ui_core::Rect,
    name: &str,
    text: &str,
    style: &TextEditStyle,
) {
    elements.push(Element::TextBox(TextBoxElement {
        x: rect.x,
        y: rect.y,
        width: rect.width,
        height: rect.height,
        radius: style.radius,
        fill: style.fill,
        border: style.border,
        border_width: style.border_width,
        border_width_fixed: true,
        content_gap: 2.0,
        selection_background: style.selection_background,
        selection_color: style.selection_color,
        caret_color: style.caret_color,
        text_color: style.text_color,
        read_only: style.read_only,
        deselect_on_blur: true,
        auto_line_wrap: style.auto_line_wrap,
        line_spacing: 0,
        font_name: None,
        font_flag: 0,
        handlers: Vec::new(),
        text: text.to_owned(),
        font: style.font,
        size: Some(style.size),
        region_name: name.to_owned(),
        h_scroll: TextBoxScroll::default(),
        v_scroll: TextBoxScroll::default(),
    }));
}

impl super::View {
    /// 加一个单行文本编辑框；输入结果通过 `AppEvent::TextChanged { name, .. }` 交回。
    ///
    /// `text` 是当前文本（应用状态）；宿主会按它同步，用户输入后应用先更新状态再重建视图。
    pub fn text_edit(
        &mut self,
        name: impl Into<String>,
        text: impl Into<String>,
        style: TextEditStyle,
    ) -> cloud_ui_core::NodeId {
        let mut node = cloud_ui_core::Node::new(cloud_ui_core::NodeKind::Control);
        node.width = cloud_ui_core::SizeSpec::Auto;
        node.height = cloud_ui_core::SizeSpec::Fixed(style.height);
        self.push(
            node,
            super::Widget::TextEdit {
                name: name.into(),
                text: text.into(),
                style,
            },
        )
    }

    /// 加一个多行文本编辑框（自动换行、内部滚动条由宿主查询后回写）。
    pub fn text_box(
        &mut self,
        name: impl Into<String>,
        text: impl Into<String>,
        style: TextEditStyle,
    ) -> cloud_ui_core::NodeId {
        let mut node = cloud_ui_core::Node::new(cloud_ui_core::NodeKind::Control);
        node.width = cloud_ui_core::SizeSpec::Auto;
        node.height = cloud_ui_core::SizeSpec::Fixed(style.height);
        self.push(
            node,
            super::Widget::TextBox {
                name: name.into(),
                text: text.into(),
                style,
            },
        )
    }

    /// 加一个自绘文本输入；编辑状态由调用方持有的 [`Editor`] 提供。
    ///
    /// 绘制与点击命中已接入；`self-drawn-text` feature 下由 `AppLayout` 负责焦点、键盘和鼠标。
    #[allow(clippy::too_many_arguments)]
    pub fn self_drawn_text_edit(
        &mut self,
        name: impl Into<String>,
        editor: Rc<RefCell<Editor>>,
        geometry: Rc<TextGeometry>,
        style: TextEditStyle,
        focused: bool,
        caret_visible: bool,
        multiline: bool,
    ) -> cloud_ui_core::NodeId {
        let mut node = cloud_ui_core::Node::new(cloud_ui_core::NodeKind::Control);
        node.width = cloud_ui_core::SizeSpec::Auto;
        node.height = cloud_ui_core::SizeSpec::Fixed(style.height);
        self.push(
            node,
            super::Widget::SelfDrawnTextEdit {
                name: name.into(),
                editor,
                geometry,
                style,
                multiline,
                focused,
                caret_visible,
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numeric_mode_reaches_the_text_edit_element() {
        let mut view = crate::view::View::new(200.0, 40.0);
        let style = TextEditStyle {
            numeric_mode: true,
            ..TextEditStyle::default()
        };
        view.text_edit("number", "12", style);
        let document =
            view.build(|text, _slot, size| (text.chars().count() as f32 * size * 0.6, size * 1.25));
        let edit = document
            .elements
            .iter()
            .find_map(|element| match element {
                cloud_ui_render::Element::TextEdit(edit) => Some(edit),
                _ => None,
            })
            .expect("text edit");
        assert!(edit.numeric_mode);
    }

    #[test]
    fn self_drawn_text_edit_emits_text_and_caret() {
        let mut view = crate::view::View::new(200.0, 40.0);
        let editor = Rc::new(RefCell::new(Editor::new("hi")));
        let geometry = Rc::new(TextGeometry::default());
        view.self_drawn_text_edit(
            "input",
            Rc::clone(&editor),
            geometry,
            TextEditStyle::default(),
            true,
            true,
            false,
        );
        let document =
            view.build(|text, _slot, size| (text.chars().count() as f32 * size * 0.6, size * 1.25));
        assert!(document.regions.iter().any(|region| region.name == "input"));
        let panel = document
            .elements
            .iter()
            .find_map(|element| match element {
                cloud_ui_render::Element::SelfDrawingPanel(panel) => Some(panel),
                _ => None,
            })
            .expect("自绘内容面板");
        assert!(panel.children.iter().any(|element| matches!(
            element,
            cloud_ui_render::Element::Text { text, .. } if text == "hi"
        )));
        assert!(panel.children.iter().any(|element| matches!(
            element,
            cloud_ui_render::Element::Rect { width, .. } if (*width - 1.5).abs() < f32::EPSILON
        )));
    }

    #[test]
    fn integer_range_reaches_the_text_edit_element() {
        let mut view = crate::view::View::new(200.0, 40.0);
        let style = TextEditStyle {
            integer_range: Some((0, 255)),
            ..TextEditStyle::default()
        };
        view.text_edit("channel", "255", style);
        let document =
            view.build(|text, _slot, size| (text.chars().count() as f32 * size * 0.6, size * 1.25));
        let edit = document
            .elements
            .iter()
            .find_map(|element| match element {
                cloud_ui_render::Element::TextEdit(edit) => Some(edit),
                _ => None,
            })
            .expect("text edit");
        assert_eq!(edit.integer_range, Some((0, 255)));
    }
}
