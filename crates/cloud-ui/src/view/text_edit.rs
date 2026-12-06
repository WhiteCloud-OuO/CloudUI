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

    /// 多行编辑框的行间额外间距，单位**物理像素**（缺省 6）；按窗口 DPI 换算成点。
    pub line_spacing: u16,

    /// 失去焦点时是否保留选中的文本；`false`（默认）= 取消选中，只留光标。
    pub keep_selection_on_blur: bool,

    /// 整个编辑框（边框 / 背景 / 文字 / 光标）的不透明度；`255` = 不透明。
    pub opacity: u8,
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
            line_spacing: 6,
            keep_selection_on_blur: false,
            opacity: 255,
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
    scale: f32,
    measure: &mut F,
) where
    F: FnMut(&str, FontSlot, f32) -> (f32, f32),
{
    let border = style.border.unwrap_or(Color::rgb(62, 62, 72));
    let fill = style.fill.unwrap_or(Color::rgb(24, 24, 30));
    let text_color = style.text_color.unwrap_or(Color::rgb(230, 230, 235));
    let selection_background = style
        .selection_background
        .unwrap_or(Color::rgba(80, 120, 220, 140));
    let selection_text = style.selection_color.unwrap_or(Color::rgb(255, 255, 255));
    let caret_color = style.caret_color.unwrap_or(text_color);
    let width = style.border_width.max(0.0).min(local.width * 0.5);
    // 四边统一 `width`：之前左右各多 2 点，看起来比上下粗。
    let inner = cloud_ui_core::Rect::new(
        local.x + width,
        local.y + width,
        (local.width - width * 2.0).max(1.0),
        (local.height - width * 2.0).max(1.0),
    );
    // 文字 / 选区 / 光标与控件四周至少留「圆角半径」的间隙（高 DPI 下按比例只多不少）。
    let padding = style.radius.max(0.0);
    let content = cloud_ui_core::Rect::new(
        inner.x + padding,
        inner.y + padding,
        (inner.width - padding * 2.0).max(1.0),
        (inner.height - padding * 2.0).max(1.0),
    );

    let editor = editor.borrow();
    let display = editor.display_text();
    let line_height = style.size * 1.35;
    // 行间距单位是物理像素，换成点再交给布局。
    let line_gap = style.line_spacing as f32 / scale.max(f32::EPSILON);
    let layout = cloud_ui_text::layout(
        &editor,
        LayoutStyle {
            width: content.width,
            wrap: multiline && style.auto_line_wrap,
            line_height,
            line_gap,
        },
        |text| measure(text, style.font, style.size).0,
    );
    geometry.rect.set(rect);
    geometry.content.set(cloud_ui_core::Rect::new(
        rect.x + content.x - local.x,
        rect.y + content.y - local.y,
        content.width,
        content.height,
    ));
    *geometry.layout.borrow_mut() = Some(layout.clone());
    let top = if multiline {
        content.y
    } else {
        content.y + ((content.height - line_height) * 0.5).max(0.0)
    };
    // 面板内部坐标相对 `local` 左上角。
    let origin_x = content.x - local.x;
    let origin_y = content.y - local.y;
    let top_inner = top - content.y;
    let selection = editor.cursor().selection();
    let mut children = Vec::new();
    for rect in &layout.selection {
        children.push(Element::Rect {
            x: origin_x + rect.x,
            y: origin_y + top_inner + rect.y,
            width: rect.width,
            height: rect.height,
            radius: 0.0,
            color: selection_background,
        });
    }
    for (index, line) in layout.lines.iter().enumerate() {
        let text = &display[line.start..line.end];
        if text.is_empty() {
            continue;
        }
        // 选区内的文字用独立的选中色，其余用正文色。
        let selected_start = selection.start.max(line.start).min(line.end);
        let selected_end = selection.end.max(selected_start).min(line.end);
        let mut cuts = vec![line.start];
        if selected_start > line.start {
            cuts.push(selected_start);
        }
        if selected_end > selected_start {
            cuts.push(selected_end);
        }
        if line.end > *cuts.last().unwrap_or(&line.start) {
            cuts.push(line.end);
        }
        for pair in cuts.windows(2) {
            let (from, to) = (pair[0], pair[1]);
            if from >= to {
                continue;
            }
            let x = layout.stops[index]
                .iter()
                .find(|stop| stop.pos == from)
                .map_or(0.0, |stop| stop.x);
            let selected = from >= selected_start && from < selected_end;
            children.push(Element::Text {
                x: origin_x + x,
                y: origin_y + top_inner + line.y,
                text: display[from..to].to_owned(),
                size: style.size,
                slot: style.font,
                color: if selected { selection_text } else { text_color },
                italic: false,
            });
        }
    }
    let mut caret_x = layout.caret.x;
    if let Some(preedit) = editor.preedit() {
        let y = origin_y + top_inner + layout.caret.y;
        let width = measure(&preedit.text, style.font, style.size).0;
        children.push(Element::Text {
            x: origin_x + caret_x,
            y,
            text: preedit.text.clone(),
            size: style.size,
            slot: style.font,
            color: text_color,
            italic: false,
        });
        children.push(Element::Line {
            from: (origin_x + caret_x, y + layout.caret.height - 1.5),
            to: (origin_x + caret_x + width, y + layout.caret.height - 1.5),
            thickness: 1.0,
            color: text_color,
        });
        caret_x += width;
    }
    if focused && caret_visible {
        children.push(Element::Rect {
            x: origin_x + caret_x,
            y: origin_y + top_inner + layout.caret.y,
            width: 1.5,
            height: layout.caret.height,
            radius: 0.0,
            color: caret_color,
        });
    }
    // 整个编辑框画到一块离屏画布（双缓冲），再按 `opacity` 合成回窗口。
    let draw = vec![
        Element::Rect {
            x: 0.0,
            y: 0.0,
            width: local.width,
            height: local.height,
            radius: style.radius,
            color: border,
        },
        Element::Rect {
            x: inner.x - local.x,
            y: inner.y - local.y,
            width: inner.width,
            height: inner.height,
            radius: (style.radius - width).max(0.0),
            color: fill,
        },
    ];
    elements.push(Element::SelfDrawingPanel(
        cloud_ui_render::SelfDrawingPanel {
            x: local.x,
            y: local.y,
            width: local.width,
            height: local.height,
            clip: true,
            opacity: style.opacity,
            draw,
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
    fn self_drawn_border_has_the_same_thickness_on_every_side() {
        let mut view = crate::view::View::new(200.0, 40.0);
        let editor = Rc::new(RefCell::new(Editor::new("hi")));
        let geometry = Rc::new(TextGeometry::default());
        let style = TextEditStyle {
            border_width: 1.0,
            radius: 6.0,
            ..TextEditStyle::default()
        };
        view.self_drawn_text_edit(
            "input",
            Rc::clone(&editor),
            geometry,
            style,
            false,
            false,
            false,
        );
        let document =
            view.build(|text, _slot, size| (text.chars().count() as f32 * size * 0.6, size * 1.25));
        let panel = document
            .elements
            .iter()
            .find_map(|element| match element {
                cloud_ui_render::Element::SelfDrawingPanel(panel) => Some(panel),
                _ => None,
            })
            .expect("自绘编辑框面板");
        let fill = panel
            .draw
            .iter()
            .find_map(|element| match element {
                cloud_ui_render::Element::Rect { x, y, width, .. } if *y > 0.0 => {
                    Some((*x, *width))
                }
                _ => None,
            })
            .expect("内部填充矩形");
        assert!((fill.0 - 1.0).abs() < f32::EPSILON, "左边框 1 点");
        assert!(
            (fill.1 - (panel.width - 2.0)).abs() < f32::EPSILON,
            "右边框也是 1 点"
        );
        let text_x = panel
            .children
            .iter()
            .find_map(|element| match element {
                cloud_ui_render::Element::Text { x, .. } => Some(*x),
                _ => None,
            })
            .expect("正文元素");
        assert!(
            (text_x - 7.0).abs() < f32::EPSILON,
            "文字区与边框之间留一个圆角半径（6 点）"
        );
    }

    #[test]
    fn self_drawn_opacity_reaches_the_offscreen_panel() {
        let mut view = crate::view::View::new(200.0, 40.0);
        let editor = Rc::new(RefCell::new(Editor::new("hi")));
        let geometry = Rc::new(TextGeometry::default());
        let style = TextEditStyle {
            opacity: 128,
            ..TextEditStyle::default()
        };
        view.self_drawn_text_edit(
            "input",
            Rc::clone(&editor),
            geometry,
            style,
            false,
            false,
            false,
        );
        let document =
            view.build(|text, _slot, size| (text.chars().count() as f32 * size * 0.6, size * 1.25));
        let panel = document
            .elements
            .iter()
            .find_map(|element| match element {
                cloud_ui_render::Element::SelfDrawingPanel(panel) => Some(panel),
                _ => None,
            })
            .expect("自绘编辑框面板");
        assert_eq!(panel.opacity, 128);
        assert!(panel.clip, "编辑框走离屏画布（双缓冲）");
    }

    #[test]
    fn selected_text_uses_the_selection_text_color() {
        let mut view = crate::view::View::new(200.0, 40.0);
        let editor = Rc::new(RefCell::new(Editor::new("abc")));
        editor
            .borrow_mut()
            .set_cursor(cloud_ui_text::Cursor::span(1, 2));
        let geometry = Rc::new(TextGeometry::default());
        let style = TextEditStyle {
            text_color: Some(Color::rgb(10, 20, 30)),
            selection_color: Some(Color::rgb(200, 210, 220)),
            ..TextEditStyle::default()
        };
        view.self_drawn_text_edit(
            "input",
            Rc::clone(&editor),
            geometry,
            style,
            true,
            true,
            false,
        );
        let document =
            view.build(|text, _slot, size| (text.chars().count() as f32 * size * 0.6, size * 1.25));
        let panel = document
            .elements
            .iter()
            .find_map(|element| match element {
                cloud_ui_render::Element::SelfDrawingPanel(panel) => Some(panel),
                _ => None,
            })
            .expect("自绘编辑框面板");
        let color_of = |text: &str| {
            panel.children.iter().find_map(|element| match element {
                cloud_ui_render::Element::Text {
                    text: value, color, ..
                } if value == text => Some(*color),
                _ => None,
            })
        };
        assert_eq!(color_of("a"), Some(Color::rgb(10, 20, 30)));
        assert_eq!(color_of("b"), Some(Color::rgb(200, 210, 220)));
        assert_eq!(color_of("c"), Some(Color::rgb(10, 20, 30)));
    }

    #[test]
    fn line_spacing_is_a_physical_pixel_gap() {
        let mut view = crate::view::View::new(200.0, 120.0);
        // 150% DPI：6 物理像素 = 4 点。
        view.set_dpi(144);
        let editor = Rc::new(RefCell::new(Editor::new("a\nb")));
        let geometry = Rc::new(TextGeometry::default());
        let style = TextEditStyle {
            line_spacing: 6,
            ..TextEditStyle::default()
        };
        view.self_drawn_text_edit(
            "input",
            Rc::clone(&editor),
            geometry,
            style,
            false,
            false,
            true,
        );
        let document =
            view.build(|text, _slot, size| (text.chars().count() as f32 * size * 0.6, size * 1.25));
        let panel = document
            .elements
            .iter()
            .find_map(|element| match element {
                cloud_ui_render::Element::SelfDrawingPanel(panel) => Some(panel),
                _ => None,
            })
            .expect("自绘编辑框面板");
        let ys: Vec<f32> = panel
            .children
            .iter()
            .filter_map(|element| match element {
                cloud_ui_render::Element::Text { y, text, .. } if !text.is_empty() => Some(*y),
                _ => None,
            })
            .collect();
        assert_eq!(ys.len(), 2, "两行文本");
        let line_height = 14.0 * 1.35;
        assert!(
            (ys[1] - ys[0] - (line_height + 4.0)).abs() < 0.01,
            "行步长 = 行高 + 6 物理像素（150% DPI 下 4 点）"
        );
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
