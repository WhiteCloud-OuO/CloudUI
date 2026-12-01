//! QuickFontBox：下拉式字体选择复合控件 + 其内置辅助窗口。
//!
//! 按钮只显示“字体名称, 字号,字型代码”；辅助窗口负责字体枚举、字号、字型和预览。
//! 修改属性不会收起辅助窗口，只有再次点按钮 / Esc / 关窗才收起。

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use cloud_ui::{
    AppEvent, Application, Context, RenderSettings, SelfDrawingPanelStyle,
    SelfDrawingPanelStyledText, TextEditStyle, TextListState, Theme, View, WindowId, WindowOptions,
};
use cloud_ui_render::Document;
use cloud_ui_render::system_fonts;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetWindowThreadProcessId, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER,
    SetWindowPos,
};

const BUTTON_WIDTH: f32 = 360.0;
/// 字体列表基准宽度、两列之间的水平间隔、面板左 / 上内边距（点）。
const LIST_WIDTH: f32 = 300.0;
const COLUMN_GAP: f32 = 12.0;
const POPUP_PADDING: f32 = 12.0;
/// 字体列表要比基准宽度再少 3 物理像素。
const LIST_WIDTH_TRIM: f32 = 3.0;
/// 最长复选框到辅助窗口右边的物理像素间隔。
const POPUP_RIGHT_GAP: f32 = 8.0;
/// 预览底部到辅助窗口底部的物理像素间隔。
const POPUP_BOTTOM_GAP: f32 = 10.0;
const PREVIEW_HEIGHT: f32 = 80.0;
/// 辅助窗口左上角的标题文字。
const POPUP_LABEL: &str = "更改字体属性";
const CHECK_LABEL_GAP: f32 = 6.0;
/// 辅助窗口与按钮之间的垂直间隔（物理像素）。
const POPUP_GAP: i32 = 8;
const MIN_SIZE: u32 = 7;
/// 复选框行高与行间垂直间隔（点）。
const CHECK_ROW_HEIGHT: f32 = 20.0;
const CHECK_GAP: f32 = 10.0;

/// 当前字体选择。
#[derive(Debug, Clone)]
pub struct FontSelection {
    pub family: String,
    pub size: u32,
    pub bold: bool,
    pub light: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
}

impl FontSelection {
    /// 字型代码：N 正常；B/S 互斥，I/U/T 可组合。
    pub fn code(&self) -> String {
        let mut code = String::new();
        if self.bold {
            code.push('B');
        } else if self.light {
            code.push('S');
        }
        if self.italic {
            code.push('I');
        }
        if self.underline {
            code.push('U');
        }
        if self.strike {
            code.push('T');
        }
        if code.is_empty() {
            "N".to_owned()
        } else {
            code
        }
    }

    /// 按钮 / 状态行显示的文字：`字体名, 字号,代码`。
    pub fn summary(&self) -> String {
        format!("{}, {},{}", self.family, self.size, self.code())
    }

    /// 预览用的字重；B = 700，S = 300，其余 400。
    pub fn weight(&self) -> u16 {
        if self.bold {
            700
        } else if self.light {
            300
        } else {
            400
        }
    }
}

/// 下拉式字体选择框。
pub struct QuickFontBox {
    name: String,
    fonts: Vec<String>,
    selection: Rc<RefCell<FontSelection>>,
    open: Rc<Cell<bool>>,
    expanded: bool,
    window: Option<WindowId>,
    margin: i32,
}

impl QuickFontBox {
    pub fn new(name: impl Into<String>) -> Self {
        let mut fonts = system_fonts::families();
        fonts.retain(|family| {
            let family = family.trim();
            !family.is_empty() && !family.starts_with('@')
        });
        let family = pick_initial_font(&fonts);
        if !fonts
            .iter()
            .any(|candidate| candidate.eq_ignore_ascii_case(&family))
        {
            fonts.insert(0, family.clone());
        }
        Self {
            name: name.into(),
            fonts,
            selection: Rc::new(RefCell::new(FontSelection {
                family,
                size: 15,
                bold: false,
                light: false,
                italic: true,
                underline: false,
                strike: false,
            })),
            open: Rc::new(Cell::new(false)),
            expanded: false,
            window: None,
            margin: 0,
        }
    }

    pub fn summary(&self) -> String {
        self.selection.borrow().summary()
    }

    pub fn is_expanded(&self) -> bool {
        self.expanded
    }

    /// 给 `AppLayout` 的 custom 节点画按钮。
    pub fn view(&self, view: &mut View, theme: &Theme, name: &str) -> cloud_ui::NodeId {
        let mut style = theme.drop_down_button();
        style.width = BUTTON_WIDTH;
        style.editable = false;
        style.text = self.summary();
        style.expanded = self.expanded;
        view.drop_down_button(name, style)
    }

    pub fn sync(&mut self, ctx: &Context) {
        let closed = self.expanded
            && (self.window.is_none()
                || self.window.is_some_and(|window| !window.is_open())
                || !self.open.get());
        if closed {
            self.window = None;
            self.expanded = false;
            ctx.request_redraw();
        }
    }

    pub fn handle(&mut self, ctx: &Context, event: &AppEvent) {
        if let AppEvent::DropDownButtonChanged { name, expanded } = event
            && name == &self.name
        {
            if *expanded {
                self.open(ctx);
            } else {
                self.close();
            }
        }
    }

    /// 主窗口移动 / 缩放后重新贴住按钮。
    pub fn reposition(&self, ctx: &Context) {
        let Some(window) = self.window else {
            return;
        };
        let Some(rect) = ctx.region_screen_rect(&self.name) else {
            return;
        };
        self.place(ctx, window, rect);
    }

    pub fn close(&mut self) {
        if let Some(window) = self.window.take() {
            window.close();
        }
        self.expanded = false;
        self.open.set(false);
    }

    fn open(&mut self, ctx: &Context) {
        if self.expanded || self.window.is_some() {
            return;
        }
        let Some(rect) = ctx.region_screen_rect(&self.name) else {
            return;
        };
        self.open.set(true);
        let popup = FontPopup::new(
            self.selection.clone(),
            self.fonts.clone(),
            self.open.clone(),
            ctx.hwnd(),
        );
        let render_settings = RenderSettings {
            candidate_font: (popup_font_family(&self.fonts), 16.0),
            ..RenderSettings::default()
        };
        let Some(window) = ctx.open_window(
            WindowOptions {
                title: POPUP_LABEL.to_owned(),
                size: (popup_width(ctx), popup_height(ctx)),
                min_size: None,
                decorations: cloud_ui::Decorations::None,
                top_most: true,
                movable: false,
                shadow: true,
                corner_radius: 10.0,
                render_settings,
                ..WindowOptions::default()
            },
            popup,
        ) else {
            self.open.set(false);
            return;
        };
        self.window = Some(window);
        self.expanded = true;
        // 定位用辅助窗口自己的阴影留白，不用 owner 的。
        self.margin = window
            .shadow_margin()
            .unwrap_or_else(|| ctx.shadow_margin());
        self.place(ctx, window, rect);
        window.request_redraw();
    }

    fn place(&self, _ctx: &Context, window: WindowId, rect: (i32, i32, i32, i32)) {
        let x = rect.0 - self.margin;
        let y = rect.1 + rect.3 + POPUP_GAP - self.margin;
        unsafe {
            let _ = SetWindowPos(
                HWND(window.raw() as _),
                None,
                x,
                y,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }
}

impl Drop for QuickFontBox {
    fn drop(&mut self) {
        if let Some(window) = self.window.take() {
            window.close();
        }
    }
}

fn pick_initial_font(fonts: &[String]) -> String {
    for preferred in [
        "更纱黑体 UI SC",
        "Microsoft YaHei UI",
        "Microsoft YaHei",
        "Segoe UI",
        "Arial",
    ] {
        if let Some(font) = fonts
            .iter()
            .find(|font| font.eq_ignore_ascii_case(preferred))
        {
            return font.clone();
        }
    }
    fonts
        .first()
        .cloned()
        .unwrap_or_else(|| "Segoe UI".to_owned())
}

/// 辅助窗口除预览外的文字字体：优先更纱黑体 UI SC，兜底微软雅黑。
///
/// 字体列表来自 DirectWrite，枚举名优先取 en-US，所以同时写中英文别名。
fn popup_font_family(fonts: &[String]) -> String {
    for preferred in [
        "Sarasa UI SC",
        "更纱黑体 UI SC",
        "Microsoft YaHei",
        "Microsoft YaHei UI",
        "微软雅黑",
        "Segoe UI",
    ] {
        if let Some(font) = fonts
            .iter()
            .find(|font| font.eq_ignore_ascii_case(preferred))
        {
            return font.clone();
        }
    }
    // 都没有时留空，用渲染器的界面字体，避免落到列表里的第一个陌生字体。
    String::new()
}

/// 字体列表实际宽度（点）：基准宽度减去 3 物理像素。
fn list_width(ctx: &Context) -> f32 {
    let scale = ctx.dpi() as f32 / 96.0;
    LIST_WIDTH - LIST_WIDTH_TRIM / scale
}

/// 五个复选框里最长的一行（复选框 + 6 + 标签）的宽度（点）。
fn checkbox_column_width(ctx: &Context) -> f32 {
    let theme = Theme::light();
    let label = theme.label();
    let checkbox = theme.check_box().size;
    ["粗体 B", "细体 S", "斜体 I", "下划线 U", "删除线 T"]
        .iter()
        .map(|text| {
            let (width, _) = ctx.measure_text(text, label.slot, label.size);
            checkbox + CHECK_LABEL_GAP + width
        })
        .fold(0.0, f32::max)
}

/// 复选框列的高度（点）：编辑框 + 5 个复选框 + 行间隔。
fn checkbox_column_height() -> f32 {
    let theme = Theme::light();
    theme.text_edit().height + CHECK_GAP + CHECK_ROW_HEIGHT * 5.0 + CHECK_GAP * 4.0
}

/// 让最长复选框右边缘到辅助窗口右边正好间隔 8 物理像素。
fn popup_width(ctx: &Context) -> f32 {
    let scale = ctx.dpi() as f32 / 96.0;
    POPUP_PADDING
        + list_width(ctx)
        + COLUMN_GAP
        + checkbox_column_width(ctx)
        + POPUP_RIGHT_GAP / scale
}

/// 辅助窗口高度：内容正好排到预览底部，底部再留 10 物理像素。
fn popup_height(ctx: &Context) -> f32 {
    let scale = ctx.dpi() as f32 / 96.0;
    let theme = Theme::light();
    let muted = theme.muted();
    let (_, label_height) = ctx.measure_text(POPUP_LABEL, muted.slot, muted.size);
    let gap = 10.0 / scale;
    POPUP_PADDING
        + label_height
        + gap
        + checkbox_column_height()
        + gap
        + PREVIEW_HEIGHT
        + POPUP_BOTTOM_GAP / scale
}

/// QuickFontBox 的内置辅助窗口。
struct FontPopup {
    selection: Rc<RefCell<FontSelection>>,
    fonts: Vec<String>,
    open: Rc<Cell<bool>>,
    owner: HWND,
    list_state: TextListState,
    size_text: String,
    loaded_family: Option<String>,
    pointer: Option<(f32, f32)>,
}

impl FontPopup {
    fn new(
        selection: Rc<RefCell<FontSelection>>,
        fonts: Vec<String>,
        open: Rc<Cell<bool>>,
        owner: HWND,
    ) -> Self {
        let selected = {
            let selection = selection.borrow();
            fonts
                .iter()
                .position(|font| font.eq_ignore_ascii_case(&selection.family))
        };
        let size_text = selection.borrow().size.to_string();
        Self {
            selection,
            fonts,
            open,
            owner,
            list_state: TextListState {
                selected,
                ..TextListState::default()
            },
            size_text,
            loaded_family: None,
            pointer: None,
        }
    }

    fn invalidate_owner(&self) {
        unsafe {
            let _ = InvalidateRect(Some(self.owner), None, false);
        }
    }

    fn on_pointer(&mut self, _ctx: &mut Context, event: &AppEvent) {
        match event {
            AppEvent::MouseMoved { x, y } => self.pointer = Some((*x, *y)),
            AppEvent::MouseLeft => self.pointer = None,
            _ => {}
        }
    }

    fn on_font_list(&mut self, ctx: &mut Context, event: &AppEvent) {
        if let AppEvent::RegionClicked(name) = event
            && let Some(index) = name
                .strip_prefix("font-list#")
                .and_then(|index| index.parse::<usize>().ok())
            && let Some(font) = self.fonts.get(index)
        {
            {
                let mut selection = self.selection.borrow_mut();
                selection.family = font.clone();
            }
            self.list_state.selected = Some(index);
            ctx.load_font_family(font);
            self.loaded_family = Some(font.clone());
            self.invalidate_owner();
        }
    }

    fn on_size_changed(&mut self, _ctx: &mut Context, event: &AppEvent) {
        if let AppEvent::TextChanged { name, text } = event
            && name == "font-size"
        {
            self.size_text = text.clone();
            let size = text.parse::<u32>().unwrap_or(MIN_SIZE).max(MIN_SIZE);
            self.selection.borrow_mut().size = size;
            self.invalidate_owner();
        }
    }

    fn on_size_commit(&mut self, _ctx: &mut Context, event: &AppEvent) {
        let commit = match event {
            AppEvent::TextFocusChanged { name, focused } => name == "font-size" && !*focused,
            AppEvent::TextKey { name, vk, .. } => name == "font-size" && *vk == 0x0D,
            _ => false,
        };
        if commit {
            let size = self.selection.borrow().size.max(MIN_SIZE);
            self.selection.borrow_mut().size = size;
            self.size_text = size.to_string();
            self.invalidate_owner();
        }
    }

    fn on_bold(&mut self, _ctx: &mut Context, event: &AppEvent) {
        if let AppEvent::CheckBoxChanged { name, value } = event
            && name == "font-bold"
        {
            let mut selection = self.selection.borrow_mut();
            selection.bold = *value;
            if *value {
                selection.light = false;
            }
            drop(selection);
            self.invalidate_owner();
        }
    }

    fn on_light(&mut self, _ctx: &mut Context, event: &AppEvent) {
        if let AppEvent::CheckBoxChanged { name, value } = event
            && name == "font-light"
        {
            let mut selection = self.selection.borrow_mut();
            selection.light = *value;
            if *value {
                selection.bold = false;
            }
            drop(selection);
            self.invalidate_owner();
        }
    }

    fn on_italic(&mut self, _ctx: &mut Context, event: &AppEvent) {
        if let AppEvent::CheckBoxChanged { name, value } = event
            && name == "font-italic"
        {
            self.selection.borrow_mut().italic = *value;
            self.invalidate_owner();
        }
    }

    fn on_underline(&mut self, _ctx: &mut Context, event: &AppEvent) {
        if let AppEvent::CheckBoxChanged { name, value } = event
            && name == "font-underline"
        {
            self.selection.borrow_mut().underline = *value;
            self.invalidate_owner();
        }
    }

    fn on_strike(&mut self, _ctx: &mut Context, event: &AppEvent) {
        if let AppEvent::CheckBoxChanged { name, value } = event
            && name == "font-strike"
        {
            self.selection.borrow_mut().strike = *value;
            self.invalidate_owner();
        }
    }

    fn on_escape(&mut self, ctx: &mut Context, event: &AppEvent) {
        if let AppEvent::Key { vk, pressed: true } | AppEvent::TextKey { vk, .. } = event
            && *vk == 0x1B
        {
            ctx.close();
        }
    }

    fn on_focus(&mut self, ctx: &mut Context, event: &AppEvent) {
        if let AppEvent::Focused(false) = event {
            let foreground = unsafe { GetForegroundWindow() };
            let mut foreground_pid = 0u32;
            let mut popup_pid = 0u32;
            unsafe {
                GetWindowThreadProcessId(foreground, Some(&mut foreground_pid));
                GetWindowThreadProcessId(ctx.hwnd(), Some(&mut popup_pid));
            }
            // 字号编辑框是 popup 拥有的独立 RichEdit 宿主，前台会是另一个窗口；
            // 同一进程的窗口都不算“切走应用”。
            if foreground_pid != popup_pid {
                ctx.close();
            }
        }
    }
}

impl Drop for FontPopup {
    fn drop(&mut self) {
        self.open.set(false);
        self.invalidate_owner();
    }
}

impl Application for FontPopup {
    fn update(&mut self, ctx: &mut Context) {
        let family = self.selection.borrow().family.clone();
        if self.loaded_family.as_deref() != Some(family.as_str()) {
            ctx.load_font_family(&family);
            self.loaded_family = Some(family);
        }

        let events = ctx.events().to_vec();
        for event in &events {
            self.on_pointer(ctx, event);
            self.on_font_list(ctx, event);
            self.on_size_changed(ctx, event);
            self.on_size_commit(ctx, event);
            self.on_bold(ctx, event);
            self.on_light(ctx, event);
            self.on_italic(ctx, event);
            self.on_underline(ctx, event);
            self.on_strike(ctx, event);
            self.on_escape(ctx, event);
            self.on_focus(ctx, event);
        }
    }

    fn view(&mut self, ctx: &Context) -> Document {
        let (width, height) = ctx.size();
        let theme = Theme::light();
        let selection = self.selection.borrow().clone();
        let mut view = View::new(width, height);
        view.set_dpi(ctx.dpi());
        if let Some((x, y)) = self.pointer {
            view.pointer(x, y);
        }
        view.background_rounded(theme.background, 10.0);
        let scale = ctx.dpi() as f32 / 96.0;
        let gap = 10.0 / scale;
        let column_width = checkbox_column_width(ctx);
        let font_list_width = list_width(ctx);
        view.column(
            cloud_ui::StackStyle {
                gap,
                padding: cloud_ui::Edges {
                    top: POPUP_PADDING,
                    right: POPUP_RIGHT_GAP / scale,
                    bottom: POPUP_BOTTOM_GAP / scale,
                    left: POPUP_PADDING,
                },
            },
            |ui| {
                ui.label(POPUP_LABEL, theme.muted());
                let label = theme.label();
                let size_style = TextEditStyle {
                    size: label.size,
                    font: label.slot,
                    text_color: Some(label.color),
                    numeric_mode: true,
                    ..theme.text_edit()
                };
                let list_height = checkbox_column_height();
                ui.row(cloud_ui::StackStyle::gap(COLUMN_GAP), |row| {
                    let font_list = row.text_list(
                        "font-list",
                        &self.fonts,
                        "",
                        false,
                        {
                            let mut list_style = theme.text_list();
                            list_style.auto_height = false;
                            list_style.height = Some(list_height);
                            list_style.width = Some(font_list_width);
                            list_style
                        },
                        self.list_state.clone(),
                    );
                    row.set_width(font_list, font_list_width);

                    let style_column = row.column(cloud_ui::StackStyle::gap(CHECK_GAP), |right| {
                        let edit = right.text_edit("font-size", self.size_text.clone(), size_style);
                        right.set_width(edit, 80.0);

                        for (name, label, value) in [
                            ("font-bold", "粗体 B", selection.bold),
                            ("font-light", "细体 S", selection.light),
                            ("font-italic", "斜体 I", selection.italic),
                            ("font-underline", "下划线 U", selection.underline),
                            ("font-strike", "删除线 T", selection.strike),
                        ] {
                            let line =
                                right.row(cloud_ui::StackStyle::gap(CHECK_LABEL_GAP), |line| {
                                    let mut style = theme.check_box();
                                    style.value = value;
                                    line.check_box(name, style);
                                    line.label(label, theme.label());
                                });
                            right.set_height(line, CHECK_ROW_HEIGHT);
                        }
                    });
                    row.set_width(style_column, column_width);
                });

                let preview_selection = selection.clone();
                let preview = ui.self_drawing_panel(
                    "font-preview",
                    SelfDrawingPanelStyle::filled(theme.surface_alt, 8.0),
                    move |panel| {
                        let mut text = SelfDrawingPanelStyledText::new(
                            preview_selection.size as f32,
                            theme.text,
                        );
                        text.family = Some(preview_selection.family.clone());
                        text.weight = preview_selection.weight();
                        text.italic = preview_selection.italic;
                        text.underline = preview_selection.underline;
                        text.strike = preview_selection.strike;
                        let y = ((panel.height() - text.size * 1.25) * 0.5).max(2.0);
                        let x = ((panel.width() - text.size * 4.0) * 0.5).max(2.0);
                        panel.styled_text("示例文字", x, y, text);
                    },
                );
                ui.set_width_percent(preview, 1.0);
                ui.set_height(preview, PREVIEW_HEIGHT);
            },
        );
        view.build(|text, slot, size| ctx.measure_text(text, slot, size))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn style_codes_are_exclusive_and_ordered() {
        let mut selection = FontSelection {
            family: "Test".to_owned(),
            size: 15,
            bold: false,
            light: false,
            italic: false,
            underline: false,
            strike: false,
        };
        assert_eq!(selection.code(), "N");
        selection.italic = true;
        selection.underline = true;
        assert_eq!(selection.code(), "IU");
        selection.bold = true;
        assert_eq!(selection.code(), "BIU");
        selection.bold = false;
        selection.light = true;
        assert_eq!(selection.code(), "SIU");
        assert_eq!(selection.weight(), 300);
        assert_eq!(selection.summary(), "Test, 15,SIU");
    }

    #[test]
    fn popup_font_prefers_sarasa_then_yahei() {
        let fonts = |names: &[&str]| {
            names
                .iter()
                .map(|name| (*name).to_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            popup_font_family(&fonts(&["AaHuanLeBao", "Microsoft YaHei", "Sarasa UI SC"])),
            "Sarasa UI SC"
        );
        assert_eq!(
            popup_font_family(&fonts(&[
                "AaHuanLeBao",
                "更纱黑体 UI SC",
                "Microsoft YaHei"
            ])),
            "更纱黑体 UI SC"
        );
        assert_eq!(
            popup_font_family(&fonts(&["AaHuanLeBao", "Microsoft YaHei"])),
            "Microsoft YaHei"
        );
        assert_eq!(
            popup_font_family(&fonts(&["AaHuanLeBao", "Microsoft YaHei UI"])),
            "Microsoft YaHei UI"
        );
        assert_eq!(popup_font_family(&fonts(&["AaHuanLeBao"])), "");
    }
}
