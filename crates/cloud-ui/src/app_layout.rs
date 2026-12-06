//! 应用界面文件（JSON）：前端界面与 Rust 逻辑分离。
//!
//! **基本规则**：应用界面设计尽可能写在 JSON 文件里，Rust 只保留状态、事件与交互逻辑；
//! 例外只限库内部控件测试、渲染 / 画布级原型、动态内容暂无法用 JSON 表达的部分，
//! 详见 `docs/design/app-layout.md`。一个页面的布局放在一份 JSON 文件里；
//! 建议对应的 Rust 逻辑文件与布局文件同名（不含后缀），如 `cloud-ui.json` ↔ `cloud-ui.rs`。
//!
//! 产品把窗口内容写在一份 JSON 里（标题、尺寸、页面树、控件），Rust 只保留状态与事件处理：
//! 每帧 `AppLayout::build` 把 JSON 展开成 [`View`]，应用自己的 `Application::view` 不再手写控件。
//!
//! 这是**应用侧布局文件**的一个稳定子集，不是完整的 v2 页面树引擎：当前支持
//! `page` / `stem` / `panel` / `text` / `label` / `text_block` / `text_button` / `button` /
//! `text_edit` / `text_box` / `radio_button` / `check_box` / `switch` / `numeric_slide_rail` /
//! `drop_down_button` / `list_box` / `scrollable_page` / `combo_box` / `calendar_box` / `table` /
//! `active_panel` / `flex_spacer` / `custom` / `spacer`，布局支持 `flex` 的横 / 纵方向、`gap` 与统一 `padding`。
//! 未识别的节点类型 / 不支持的字段值直接报错，不会静默丢掉界面。完整页面树契约见
//! `docs/design/ui-layout.md`。
//!
//! 复合控件（`list_box` / `scrollable_page` / `combo_box` / `calendar_box`）的跨帧状态由
//! [`AppLayout`] 持有；应用在 `Application::update` 里每帧调用 [`AppLayout::update`]，
//! 一次完成同步、事件分发与 [`LayoutEvent`] 收集。低层输入值（文本 / radio / check / switch /
//! slide / 原始 `drop_down_button`）由后端 data 控制。
//!
//! ComboBox / CalendarBox 的辅助窗口（列表 / 日历面板）布局是控件内置的：JSON 只声明按钮、
//! 选项 / 日期与必要尺寸，不描述弹窗布局，应用也不需要再手搭一份弹窗 `View`。
//!
//! 文本字段支持 `{{path.to.value}}` 数据绑定，值来自每帧传入的 `serde_json::Value`；
//! bool / 数字字段（单选、复选、开关、滑轨值、下拉展开态、页面高度等）也支持同样的绑定。
//! 绑定默认严格：缺失、类型错误、未知字段、状态控件重名都会报错；应用可先调用
//! [`AppLayout::validate_data`] 取得完整错误列表。`custom` 节点是画布 / 动态内容的例外：
//! JSON 只留位置，Rust 侧用 [`AppLayout::register_custom`] 注册构建器。

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use cloud_ui_core::{Align, Axis, Edges, GridTrack, Justify, NodeId, Rect};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};

use crate::app::{AppEvent, Context, CursorKind, MouseButton, WindowOptions};
use crate::view::{
    ActivePanelStyle, COLLAPSE_BUTTON, COLLAPSED_HEIGHT, COLLAPSED_WIDTH, CalendarBox,
    CalendarDate, CalendarStyle, ComboBox, ComboBoxStyle, DRAG_THRESHOLD, GridStyle, HEADER_HEIGHT,
    LabelStyle, ListBoxState, ListItem, PrebuiltRow, RESIZE_BORDER, RESIZE_CORNER,
    ScrollablePageState, ScrollablePageStyle, StackStyle, TableStyle, TextBlockStyle,
    TextEditStyle, Theme, TitleBarButtons, View,
};
use cloud_ui_render::{Color, FontSlot};
use cloud_ui_text::TextType;

/// 布局文件最大字节数。
const MAX_LAYOUT_BYTES: u64 = 4 * 1024 * 1024;

/// 拖动面板到窗口边缘的吸附距离（点）。
const SNAP_DISTANCE: f32 = 12.0;
/// 拖动至少这么远才允许边缘停靠，避免轻推一下就意外停靠。
const DOCK_MIN_TRAVEL: f32 = 24.0;

/// 面板几何变化（停靠 / 展开 / 收缩）的动画时长。
const PANEL_ANIMATION: Duration = Duration::from_millis(160);
/// 展开完成后内容淡入的时长。
const PANEL_CONTENT_FADE: Duration = Duration::from_millis(140);

/// 子页面来源：磁盘目录（相对布局文件）或内嵌文本表（demo / 测试）。
#[derive(Clone)]
enum LayoutRoot {
    Disk(PathBuf),
    Embedded(Rc<HashMap<String, String>>),
}

/// 应用界面文件。
pub struct AppLayout {
    window: WindowSpec,
    page: ParsedNode,
    state: LayoutState,
    /// 根页面内容超出窗口时是否自动纵向滚动。
    scroll: bool,
    /// 根滚动视口的偏移状态。
    page_scroll: ScrollablePageState,
    /// `custom` 节点名 → 后端注册的 Rust 构建器（画布 / 动态控件例外）。
    custom: CustomRegistry,
    /// 解析时收集的 `{{path}}` 绑定；`build` 前用它校验 data。
    bindings: Vec<Binding>,
    /// 子页面实例的命名前缀；根布局为空。
    prefix: String,
    /// `active_panel.src` 的解析来源；从字符串解析时为空。
    root: Option<LayoutRoot>,
    /// 嵌套层数；根布局为 0。
    depth: usize,
    /// 最近一次窗口内容区尺寸（点），拖动 / 缩放夹紧用。
    host_size: (f32, f32),
}

/// 绑定类型；严格校验要求 data 里的值类型匹配。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum BindingKind {
    Text,
    Bool,
    Number,
}

impl BindingKind {
    fn label(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Bool => "bool",
            Self::Number => "number",
        }
    }
}

/// 一条 `{{path}}` 绑定。
#[derive(Debug, Clone)]
struct Binding {
    path: String,
    kind: BindingKind,
    location: String,
}

/// 一条绑定校验错误。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BindingError {
    /// 绑定路径。
    pub path: String,

    /// 期望的 data 类型。
    pub expected: &'static str,

    /// 实际类型 / 缺失。
    pub actual: String,

    /// 出错的节点或字段。
    pub location: String,
}

impl fmt::Display for BindingError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{}：{{{{{}}}}} 期望 {}，实际 {}",
            self.location, self.path, self.expected, self.actual
        )
    }
}

impl std::error::Error for BindingError {}

/// `custom` 节点的 Rust 构建器：前端 JSON 只给位置，后端决定画什么。
pub type CustomBuilder = Box<dyn Fn(&mut View, &Theme, &Value, &str) -> NodeId>;

/// 父子布局共享的 custom 构建器表。
type CustomRegistry = Rc<RefCell<HashMap<String, CustomBuilder>>>;

impl fmt::Debug for AppLayout {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AppLayout")
            .field("window", &self.window)
            .field("page", &self.page)
            .finish_non_exhaustive()
    }
}

/// 布局前端抛给后端的控件事件。
#[derive(Debug, Clone, PartialEq)]
pub enum LayoutEvent {
    /// `list_box` 选中行变化。
    ListSelected { name: String, index: usize },

    /// `button_slide_rail` 选中项变化。
    ButtonSlideRailSelectedIndexChanged { name: String, selected_index: u16 },

    /// `combo_box` 选中项变化。
    ComboChanged { name: String, index: usize },

    /// `combo_box` 提交的新文字（选中项或可编辑输入）。
    ComboTextChanged { name: String, text: String },

    /// `calendar_box` 选中日期变化。
    CalendarChanged { name: String, date: CalendarDate },

    /// ActivePanel 拖动 / 缩放结束、展开 / 收缩或关闭。
    ActivePanelChanged {
        name: String,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        collapsed: bool,
    },

    /// ActivePanel 因指针按下而改变了叠放顺序（移到最上层）。
    ActivePanelLayerChanged { name: String },

    /// 自绘文本编辑框的正文变化。
    TextChanged { name: String, text: String },

    /// 自绘文本编辑框获得 / 失去焦点。
    TextFocusChanged { name: String, focused: bool },

    /// 自绘文本编辑框的输入法组合串变化。
    TextPreedit { name: String, text: String },
}

/// 跨帧保存的控件状态；窗口句柄、滚动偏移、弹出窗都在这里。
#[derive(Debug, Clone)]
struct TextDrag {
    name: String,
    anchor: usize,
    /// 双击后拖动按词扩展。
    by_word: bool,
}

#[derive(Debug, Clone, Default)]
struct ButtonSlideRailState {
    selected: usize,
    list: Vec<String>,
}

#[derive(Default)]
struct LayoutState {
    lists: HashMap<String, ListBoxState>,
    pages: HashMap<String, ScrollablePageState>,
    combos: HashMap<String, ComboBox>,
    calendars: HashMap<String, CalendarBox>,
    /// 按钮滑轨的选中项：控件名 → 状态。
    rails: HashMap<String, ButtonSlideRailState>,
    /// `hint_box` 的辅助窗口状态：控件名 → 状态。
    hints: HashMap<String, crate::hint_box::HintBox>,
    /// 最近一帧的 `view::Theme`，`hint_box` 辅助窗口配色用。
    theme: Option<Theme>,
    /// 指针位置（内容点）；`hint_box` 判断悬停用。
    pointer: Option<(f32, f32)>,
    /// 列表行的 `RegionClicked` 名字 → (列表名, 行下标)。
    actions: HashMap<String, (String, usize)>,
    /// ActivePanel 子页面实例与几何状态。
    panels: HashMap<String, ActivePanelState>,
    /// ActivePanel 的绘制顺序；后写的在上层。
    panel_order: Vec<String>,
    /// 最近一次按下的面板；键盘移动 / 缩放作用在它上面。
    focused_panel: Option<String>,
    /// 实验性自绘编辑框：控件名 → 编辑状态。
    text_edits: HashMap<String, TextEditState>,
    /// 本帧编辑框的布局顺序，`Tab` / `Shift+Tab` 用。
    text_order: Vec<String>,
    /// 实验性自绘编辑框的当前焦点。
    focused_text: Option<String>,
    /// 自绘编辑框的拖选状态。
    text_drag: Option<TextDrag>,
    /// 上一次点击编辑框，用于双击选词。
    last_text_click: Option<(String, Instant, (f32, f32))>,
    /// 连续点击次数（三击全选）。
    text_click_count: u8,
    /// 光标闪烁起点。
    caret_epoch: Option<Instant>,
    events: Vec<LayoutEvent>,
}

#[derive(Debug, Clone, Copy)]
struct ResizeEdges {
    left: bool,
    right: bool,
    top: bool,
    bottom: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PanelPressMode {
    Header,
    Collapse,
    Capsule,
}

struct PanelPress {
    start: (f32, f32),
    mode: PanelPressMode,
}

struct PanelDrag {
    start: (f32, f32),
    origin: (f32, f32),
    moved: bool,
}

struct PanelResize {
    start: (f32, f32),
    origin: Rect,
    edges: ResizeEdges,
}
struct TextEditState {
    editor: std::rc::Rc<std::cell::RefCell<cloud_ui_text::Editor>>,
    geometry: std::rc::Rc<crate::view::text_edit::TextGeometry>,
    style: TextEditStyle,
    multiline: bool,
    last_external: String,
    text_type: TextType,
    /// 数值 / 密码 / 整数范围 / 只读：关闭输入法。
    ime_off: bool,
    /// 失去焦点时保留选中文本（来自 `TextEditStyle`）。
    keep_selection_on_blur: bool,
    /// IMM32 组合串在正文里的字节范围（组合串当正文插入，避免压住后面的字）。
    preedit: Option<std::ops::Range<usize>>,
    /// 上 / 下移动时保留的列位置；鼠标点击或横向移动后清空。
    vertical_goal: Cell<Option<f32>>,
}
impl LayoutState {
    /// 取（或建）自绘编辑状态，并把 data 里的文本同步进编辑器。
    fn text_editor(
        &mut self,
        name: &str,
        text: &str,
        style: &TextEditStyle,
        multiline: bool,
    ) -> (
        std::rc::Rc<std::cell::RefCell<cloud_ui_text::Editor>>,
        std::rc::Rc<crate::view::text_edit::TextGeometry>,
    ) {
        if !self.text_order.iter().any(|item| item == name) {
            self.text_order.push(name.to_owned());
        }
        let focused = self.focused_text.as_deref() == Some(name);
        let ime_off =
            style.read_only || style.text_type.needs_ime_off(style.integer_range.is_some());
        let entry = self.text_edits.entry(name.to_owned()).or_insert_with(|| {
            let editor = cloud_ui_text::Editor::new(text)
                .text_type(style.text_type)
                .integer_range(style.integer_range)
                .max_length(style.max_length)
                .read_only(style.read_only);
            TextEditState {
                editor: std::rc::Rc::new(std::cell::RefCell::new(editor)),
                geometry: std::rc::Rc::new(crate::view::text_edit::TextGeometry::default()),
                style: style.clone(),
                multiline,
                last_external: text.to_owned(),
                text_type: style.text_type,
                ime_off,
                keep_selection_on_blur: style.keep_selection_on_blur,
                preedit: None,
                vertical_goal: Cell::new(None),
            }
        });
        entry.style = style.clone();
        entry.multiline = multiline;
        entry.ime_off = ime_off;
        entry.keep_selection_on_blur = style.keep_selection_on_blur;
        {
            let mut editor = entry.editor.borrow_mut();
            editor.set_read_only(style.read_only);
            editor.set_integer_range(style.integer_range);
            editor.set_text_type(style.text_type);
            editor.set_max_length(style.max_length);
        }
        if entry.text_type != style.text_type {
            entry.text_type = style.text_type;
            entry.preedit = None;
            let mut fresh = cloud_ui_text::Editor::new(entry.last_external.as_str())
                .text_type(style.text_type)
                .integer_range(style.integer_range)
                .max_length(style.max_length)
                .read_only(style.read_only);
            fresh.set_text(text);
            entry.editor = std::rc::Rc::new(std::cell::RefCell::new(fresh));
            entry.last_external = text.to_owned();
            if focused {
                entry.geometry.follow_caret.set(true);
            }
        } else if entry.last_external != text && entry.preedit.is_none() {
            entry.editor.borrow_mut().set_text(text);
            entry.last_external = text.to_owned();
            if focused {
                entry.geometry.follow_caret.set(true);
            }
        }
        (
            std::rc::Rc::clone(&entry.editor),
            std::rc::Rc::clone(&entry.geometry),
        )
    }

    /// 登记一个由外部（如可编辑 ComboBox）持有的编辑器；文本由外部同步，这里只接焦点 / 键鼠。
    fn register_text_editor(
        &mut self,
        name: &str,
        editor: std::rc::Rc<std::cell::RefCell<cloud_ui_text::Editor>>,
        geometry: std::rc::Rc<crate::view::text_edit::TextGeometry>,
        style: &TextEditStyle,
    ) {
        if !self.text_order.iter().any(|item| item == name) {
            self.text_order.push(name.to_owned());
        }
        let entry = self
            .text_edits
            .entry(name.to_owned())
            .or_insert_with(|| TextEditState {
                editor: std::rc::Rc::clone(&editor),
                geometry: std::rc::Rc::clone(&geometry),
                style: style.clone(),
                multiline: false,
                last_external: String::new(),
                text_type: style.text_type,
                ime_off: style.read_only
                    || style.text_type.needs_ime_off(style.integer_range.is_some()),
                keep_selection_on_blur: false,
                preedit: None,
                vertical_goal: Cell::new(None),
            });
        entry.editor = editor;
        entry.geometry = geometry;
        entry.style = style.clone();
        entry.multiline = false;
        entry.keep_selection_on_blur = false;
        entry.text_type = style.text_type;
        entry.ime_off =
            style.read_only || style.text_type.needs_ime_off(style.integer_range.is_some());
        {
            let mut editor = entry.editor.borrow_mut();
            editor.set_read_only(style.read_only);
            editor.set_integer_range(style.integer_range);
            editor.set_text_type(style.text_type);
            editor.set_max_length(style.max_length);
        }
    }

    /// 光标闪烁：焦点后每 500ms 切换一次。
    fn caret_visible(&self, name: &str) -> bool {
        self.focused_text.as_deref() == Some(name)
            && self
                .caret_epoch
                .is_some_and(|epoch| (epoch.elapsed().as_millis() / 500) % 2 == 0)
    }
}

/// 视觉过渡：逻辑 rect 立即变成目标，绘制时按时间插值。
struct PanelAnimation {
    from: Rect,
    to: Rect,
    started: Instant,
    duration: Duration,
    /// 收缩动画期间仍按展开状态画，结束后再切胶囊。
    keep_expanded_visual: bool,
    /// 动画结束后是否让内容淡入（只用于从胶囊展开）。
    fade_content: bool,
}

struct ActivePanelState {
    /// 标题模板（可能含 `{{...}}`）；为空表示用 fallback。
    title_template: String,
    /// `title` 为空时用子页面 `window.title`，再退回面板名。
    fallback_title: String,
    rect: Rect,
    expanded_size: (f32, f32),
    collapsed: bool,
    visible: bool,
    min_width: f32,
    min_height: f32,
    max_width: Option<f32>,
    max_height: Option<f32>,
    layout: Box<AppLayout>,
    scroll: ScrollablePageState,
    /// 展开动画期间先只画面板框，动画结束后再构建子页面内容。
    content_ready: bool,
    /// 内容淡入的起始时间；展开动画结束后才设置。
    fade_started: Option<Instant>,
    /// 收缩动画开始时保存的滚动偏移；动画结束后恢复，避免小视口把偏移夹成 0。
    scroll_restore: Option<f32>,
    press: Option<PanelPress>,
    drag: Option<PanelDrag>,
    resize: Option<PanelResize>,
    animation: Option<PanelAnimation>,
}

/// 面板几何约束：最小 / 最大尺寸与当前窗口内容区。
#[derive(Debug, Clone, Copy)]
struct PanelLimits {
    min_width: f32,
    min_height: f32,
    max_width: Option<f32>,
    max_height: Option<f32>,
    host: (f32, f32),
}

impl PanelLimits {
    fn of(panel: &ActivePanelState, host: (f32, f32)) -> Self {
        Self {
            min_width: panel.min_width,
            min_height: panel.min_height,
            max_width: panel.max_width,
            max_height: panel.max_height,
            host,
        }
    }
}

impl ActivePanelState {
    /// 这一帧绘制用的矩形；动画期间是插值结果。
    fn visual_rect(&self, now: Instant) -> Rect {
        let Some(animation) = &self.animation else {
            return self.rect;
        };
        let elapsed = now.duration_since(animation.started).as_secs_f32();
        let total = animation.duration.as_secs_f32().max(0.0001);
        if elapsed >= total {
            return self.rect;
        }
        let t = 1.0 - (1.0 - (elapsed / total)).powi(3);
        lerp_rect(animation.from, animation.to, t)
    }

    /// 这一帧绘制用的收缩状态；收缩动画期间继续画展开面板。
    fn visual_collapsed(&self, now: Instant) -> bool {
        if let Some(animation) = &self.animation
            && animation.keep_expanded_visual
            && now.duration_since(animation.started) < animation.duration
        {
            return false;
        }
        self.collapsed
    }

    /// 内容区整体不透明度；展开动画结束后从 0 淡入到 1。
    fn content_opacity(&self, now: Instant) -> f32 {
        let Some(started) = self.fade_started else {
            return 1.0;
        };
        let elapsed = now.duration_since(started).as_secs_f32();
        let total = PANEL_CONTENT_FADE.as_secs_f32().max(0.0001);
        if elapsed >= total {
            return 1.0;
        }
        let t = (elapsed / total).clamp(0.0, 1.0);
        1.0 - (1.0 - t).powi(2)
    }
}

fn lerp_rect(from: Rect, to: Rect, t: f32) -> Rect {
    let lerp = |a: f32, b: f32| a + (b - a) * t;
    Rect::new(
        lerp(from.x, to.x),
        lerp(from.y, to.y),
        lerp(from.width, to.width),
        lerp(from.height, to.height),
    )
}

/// 逻辑 `rect` 已更新为目标，从 `from` 平滑过渡到它。
fn start_panel_animation(
    panel: &mut ActivePanelState,
    from: Rect,
    keep_expanded_visual: bool,
    fade_content: bool,
) {
    if panel.rect == from && !keep_expanded_visual {
        panel.animation = None;
        return;
    }
    panel.animation = Some(PanelAnimation {
        from,
        to: panel.rect,
        started: Instant::now(),
        duration: PANEL_ANIMATION,
        keep_expanded_visual,
        fade_content,
    });
}

/// 文件里的窗口属性。
#[derive(Debug, Clone)]
struct WindowSpec {
    title: String,
    size: (f32, f32),
    title_bar: bool,
    caption_height: Option<f32>,
    corner_radius: f32,
    show_close: bool,
    show_maximize: bool,
    show_minimize: bool,
    allow_resize: bool,
    /// 最小客户区宽 / 高；`None` = 用创建时的 `size`。
    minimum_width: Option<f32>,
    minimum_height: Option<f32>,
    /// 标题栏按钮悬停色；`None` = 使用主题值。
    close_hover_back_color: Option<Color>,
    close_hover_fore_color: Option<Color>,
    minimize_hover_back_color: Option<Color>,
    minimize_hover_fore_color: Option<Color>,
    maximize_hover_back_color: Option<Color>,
    maximize_hover_fore_color: Option<Color>,
}

/// JSON 里的尺寸值：固定点 / 百分比 / 自动 / `{{path}}` 数据绑定。
#[derive(Debug, Clone, PartialEq)]
enum Dimension {
    Fixed(f32),
    Percent(f32),
    Auto,
    Binding(String),
}

/// 解析后的尺寸值。
#[derive(Debug, Clone, Copy, PartialEq)]
enum ResolvedDimension {
    Points(f32),
    Percent(f32),
    Auto,
}

impl Dimension {
    fn resolve(&self, data: &Value) -> Option<ResolvedDimension> {
        match self {
            Self::Fixed(value) => Some(ResolvedDimension::Points(*value)),
            Self::Percent(ratio) => Some(ResolvedDimension::Percent(*ratio)),
            Self::Auto => Some(ResolvedDimension::Auto),
            Self::Binding(path) => lookup_value(data, path)
                .and_then(Value::as_f64)
                .map(|value| ResolvedDimension::Points(value as f32))
                .or_else(|| {
                    tracing::warn!(path, "布局尺寸绑定缺失或不是数字");
                    None
                }),
        }
    }
}

/// 所有流式节点共用的尺寸 / flex 属性。
#[derive(Debug, Clone, Default)]
struct LayoutAttrs {
    width: Option<Dimension>,
    height: Option<Dimension>,
    min_width: Option<f32>,
    max_width: Option<f32>,
    min_height: Option<f32>,
    max_height: Option<f32>,
    grow: Option<f32>,
    shrink: Option<f32>,
    align_self: Option<Align>,
    grid_column: Option<usize>,
    grid_row: Option<usize>,
    column_span: Option<usize>,
    row_span: Option<usize>,
}

impl LayoutAttrs {
    fn apply(&self, view: &mut View, id: NodeId, data: &Value, default_min_width: Option<f32>) {
        if let Some(width) = &self.width {
            match width.resolve(data) {
                Some(ResolvedDimension::Points(points)) => {
                    view.set_width(id, points);
                }
                Some(ResolvedDimension::Percent(ratio)) => {
                    view.set_width_percent(id, ratio);
                }
                Some(ResolvedDimension::Auto) => {
                    view.set_width_auto(id);
                }
                None => {}
            }
        }
        if let Some(height) = &self.height {
            match height.resolve(data) {
                Some(ResolvedDimension::Points(points)) => {
                    view.set_height(id, points);
                }
                Some(ResolvedDimension::Percent(ratio)) => {
                    view.set_height_percent(id, ratio);
                }
                Some(ResolvedDimension::Auto) => {
                    view.set_height_auto(id);
                }
                None => {}
            }
        }
        if let Some(min_width) = self.min_width.or(default_min_width) {
            view.set_min_width(id, min_width);
        }
        if let Some(max_width) = self.max_width {
            view.set_max_width(id, max_width);
        }
        if let Some(min_height) = self.min_height {
            view.set_min_height(id, min_height);
        }
        if let Some(max_height) = self.max_height {
            view.set_max_height(id, max_height);
        }
        if let Some(grow) = self.grow {
            view.set_grow(id, grow);
        }
        if let Some(shrink) = self.shrink {
            view.set_shrink(id, shrink);
        }
        if let Some(align) = self.align_self {
            view.set_align_self(id, align);
        }
        if let Some(column) = self.grid_column {
            view.set_grid_column(id, column);
        }
        if let Some(row) = self.grid_row {
            view.set_grid_row(id, row);
        }
        if let Some(span) = self.column_span {
            view.set_column_span(id, span);
        }
        if let Some(span) = self.row_span {
            view.set_row_span(id, span);
        }
    }
}

/// 解析后的节点：布局属性 + 控件 / 容器内容。
#[derive(Debug, Clone)]
struct ParsedNode {
    attrs: LayoutAttrs,
    node: Node,
}

/// 容器布局类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StackKind {
    Flex,
    Responsive,
    Grid,
}

/// `page` / `stem` 的布局参数；断点在构建时按窗口宽度覆盖。
#[derive(Debug, Clone)]
struct StackLayout {
    kind: StackKind,
    direction: Direction,
    wrap: bool,
    justify: Justify,
    align: Align,
    gap: f32,
    padding: Edges,
    columns: Vec<GridTrack>,
    rows: Vec<GridTrack>,
    row_gap: Option<f32>,
    column_gap: Option<f32>,
    min_item_width: Option<f32>,
    /// 已按 `max_width` 从大到小排序。
    breakpoints: Vec<Breakpoint>,
}

/// 一个响应式断点；只覆盖布局参数，不改页面树。
#[derive(Debug, Clone, Default)]
struct Breakpoint {
    max_width: f32,
    direction: Option<Direction>,
    wrap: Option<bool>,
    justify: Option<Justify>,
    align: Option<Align>,
    gap: Option<f32>,
    padding: Option<f32>,
    columns: Option<Vec<GridTrack>>,
    rows: Option<Vec<GridTrack>>,
    row_gap: Option<f32>,
    column_gap: Option<f32>,
    min_item_width: Option<f32>,
}

impl StackLayout {
    /// 按窗口内容宽度应用断点；宽断点先应用，窄断点后覆盖。
    fn resolved(&self, host_width: f32) -> Self {
        let mut layout = self.clone();
        for breakpoint in &self.breakpoints {
            if host_width > breakpoint.max_width {
                continue;
            }
            if let Some(value) = breakpoint.direction {
                layout.direction = value;
            }
            if let Some(value) = breakpoint.wrap {
                layout.wrap = value;
            }
            if let Some(value) = breakpoint.justify {
                layout.justify = value;
            }
            if let Some(value) = breakpoint.align {
                layout.align = value;
            }
            if let Some(value) = breakpoint.gap {
                layout.gap = value;
            }
            if let Some(value) = breakpoint.padding {
                layout.padding = Edges::all(value);
            }
            if let Some(value) = &breakpoint.columns {
                layout.columns = value.clone();
            }
            if let Some(value) = &breakpoint.rows {
                layout.rows = value.clone();
            }
            if let Some(value) = breakpoint.row_gap {
                layout.row_gap = Some(value);
            }
            if let Some(value) = breakpoint.column_gap {
                layout.column_gap = Some(value);
            }
            if let Some(value) = breakpoint.min_item_width {
                layout.min_item_width = Some(value);
            }
        }
        layout.breakpoints.clear();
        layout
    }
}

/// 布局节点。
#[derive(Debug, Clone)]
enum Node {
    Stack {
        layout: StackLayout,
        children: Vec<ParsedNode>,
    },
    Panel {
        padding: Option<f32>,
        children: Vec<ParsedNode>,
    },
    Text {
        text: String,
        style: TextStyle,
    },
    TextBlock {
        text: String,
        style: TextStyle,
        auto_wrap: bool,
        max_lines: usize,
        ellipsis: bool,
    },
    Button {
        name: String,
        text: String,
    },
    TextEdit {
        name: String,
        text: String,
        text_type: TextType,
        read_only: bool,
        integer_range: Option<(u32, u32)>,
        placeholder: String,
        family: Option<String>,
        ligature: bool,
        max_length: Option<usize>,
        keep_selection_on_blur: bool,
        selection_background: Option<Color>,
        selection_color: Option<Color>,
        opacity: u8,
        line_spacing: u16,
    },
    TextBox {
        name: String,
        text: String,
        auto_wrap: Option<BoolSpec>,
        read_only: bool,
        placeholder: String,
        family: Option<String>,
        ligature: bool,
        max_length: Option<usize>,
        keep_selection_on_blur: bool,
        selection_background: Option<Color>,
        selection_color: Option<Color>,
        opacity: u8,
        line_spacing: u16,
    },
    RadioButton {
        name: String,
        group: String,
        index: u64,
        value: BoolSpec,
        enabled: bool,
    },
    CheckBox {
        name: String,
        value: BoolSpec,
        enabled: bool,
    },
    Switch {
        name: String,
        value: BoolSpec,
        enabled: bool,
    },
    NumericSlideRail {
        name: String,
        width: f32,
        minimum: i64,
        maximum: i64,
        value: NumberSpec,
        enabled: bool,
    },
    ButtonSlideRail {
        name: String,
        list: Vec<String>,
        selected: usize,
        border_color: Option<Color>,
        back_color: Option<Color>,
        slider_color: Option<Color>,
        selected_item_color: Option<Color>,
        normal_item_color: Option<Color>,
    },
    DropDownButton {
        name: String,
        text: String,
        width: f32,
        editable: bool,
        expanded: BoolSpec,
    },
    FlexSpacer,
    Custom {
        name: String,
    },
    ListBox {
        name: String,
        height: f32,
        items: Vec<ListItemSpec>,
        selected: Option<usize>,
        /// 行模板子页面文件；与普通文本行二选一。
        subpage: Option<String>,
        /// 展开后的行模板根节点。
        row_template: Option<Box<ParsedNode>>,
    },
    ScrollablePage {
        name: String,
        padding: Option<f32>,
        gap: Option<f32>,
        client_gap: Option<f32>,
        scrollbar: Option<bool>,
        /// 可见性；`false` 时不建控件、只留一个 0×0 占位。
        visible: BoolSpec,
        /// 绑定的子页面文件；与 `children` 二选一。
        subpage: Option<String>,
        children: Vec<ParsedNode>,
    },
    /// 圆形提示图标 + 悬停提示小窗。
    HintBox {
        name: String,
        hint_text: String,
        /// 提示文本颜色；缺省用主题正文色。
        text_color: Option<Color>,
        /// 提示文本字体（名称 / 字号 / 字型）；缺省用槽位默认字体与 13 点常规。
        text_font: Option<crate::hint_box::HintFont>,
        /// 边框、点和竖线的颜色；缺省 `#FF333333`。
        shape_color: Option<Color>,
    },
    ComboBox {
        name: String,
        items: Vec<String>,
        selected: Option<usize>,
        placeholder: String,
        width: f32,
        editable: bool,
        max_list_height: f32,
    },
    CalendarBox {
        name: String,
        selected: Option<CalendarDate>,
        width: f32,
        placeholder: String,
        month_mode: bool,
    },
    ActivePanel(ActivePanelSpec),
    Table(TableSpec),
    Spacer,
}

/// ActivePanel 的 JSON 规格；子页面在布局加载时读入，存进 `ActivePanelState`。
#[derive(Debug, Clone)]
struct ActivePanelSpec {
    name: String,
    title: String,
    src: String,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    min_width: f32,
    min_height: f32,
    max_width: Option<f32>,
    max_height: Option<f32>,
    collapsed: bool,
}

/// 运行时新增 ActivePanel 的参数；字段含义与 JSON `active_panel` 一致。
#[derive(Debug, Clone)]
pub struct ActivePanelOptions {
    pub name: String,
    pub title: String,
    pub src: String,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub min_width: f32,
    pub min_height: f32,
    pub max_width: Option<f32>,
    pub max_height: Option<f32>,
    pub collapsed: bool,
}

impl ActivePanelOptions {
    /// 用名字与子页面 `src` 建一份缺省参数。
    pub fn new(name: impl Into<String>, src: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            title: String::new(),
            src: src.into(),
            x: 24.0,
            y: 24.0,
            width: 360.0,
            height: 260.0,
            min_width: 160.0,
            min_height: 80.0,
            max_width: None,
            max_height: None,
            collapsed: false,
        }
    }

    fn into_spec(self) -> ActivePanelSpec {
        ActivePanelSpec {
            name: self.name,
            title: self.title,
            src: self.src,
            x: self.x,
            y: self.y,
            width: self.width,
            height: self.height,
            min_width: self.min_width,
            min_height: self.min_height,
            max_width: self.max_width,
            max_height: self.max_height,
            collapsed: self.collapsed,
        }
    }
}

/// 单个 ActivePanel 的可持久化状态。
///
/// `x` / `y` 是当前左上角（收缩状态是胶囊位置）；`width` / `height` 始终是展开状态尺寸。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PanelSnapshot {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub collapsed: bool,
    pub visible: bool,
}

/// 一个 `AppLayout` 的面板层级与几何快照，递归包含每个面板的子页面快照。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PanelLayoutSnapshot {
    /// 绘制顺序（后写的在上层），名字是带前缀的完整名字。
    pub order: Vec<String>,
    /// 完整名字 → 面板状态。
    pub panels: HashMap<String, PanelSnapshot>,
    /// 完整名字 → 该面板子页面的快照。
    pub subpages: HashMap<String, PanelLayoutSnapshot>,
}

/// `list_box` 的一行。
#[derive(Debug, Clone)]
struct ListItemSpec {
    title: String,
    detail: Option<String>,
    action: Option<String>,
}

/// 布尔字段：固定值或 `{{path}}` 数据绑定。
#[derive(Debug, Clone)]
enum BoolSpec {
    Fixed(bool),
    Binding(String),
}

impl BoolSpec {
    fn resolve(&self, data: &Value) -> bool {
        match self {
            Self::Fixed(value) => *value,
            Self::Binding(path) => lookup_value(data, path)
                .and_then(Value::as_bool)
                .unwrap_or_else(|| {
                    tracing::warn!(path, "布局布尔字段缺失或不是 bool，按 false 处理");
                    false
                }),
        }
    }
}

/// 数字字段：固定值或 `{{path}}` 数据绑定。
#[derive(Debug, Clone)]
enum NumberSpec {
    Fixed(f32),
    Binding(String),
}

impl NumberSpec {
    fn resolve(&self, data: &Value) -> Option<f32> {
        match self {
            Self::Fixed(value) => Some(*value),
            Self::Binding(path) => lookup_value(data, path)
                .and_then(Value::as_f64)
                .map(|value| value as f32)
                .or_else(|| {
                    tracing::warn!(path, "布局数字字段缺失或不是数字");
                    None
                }),
        }
    }
}

/// `table` 的静态配置。
#[derive(Debug, Clone)]
struct TableSpec {
    columns: Vec<GridTrack>,
    header: Vec<TableCellSpec>,
    rows: Vec<Vec<TableCellSpec>>,
    row_gap: Option<f32>,
    padding: Option<f32>,
    cell_padding: Option<f32>,
    header_background: bool,
    separator: bool,
    full_width: bool,
}

/// `table` 的一个单元格。
#[derive(Debug, Clone)]
struct TableCellSpec {
    text: String,
    style: Option<TextStyle>,
    span: usize,
}

#[derive(Debug, Clone, Copy)]
enum Direction {
    Row,
    Column,
}

#[derive(Debug, Clone, Copy)]
enum TextStyle {
    Normal,
    Muted,
    Title,
}

/// 布局文件错误。
#[derive(Debug)]
pub struct LayoutError {
    message: String,
}

impl LayoutError {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl fmt::Display for LayoutError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for LayoutError {}

/// 读一份布局文件，限制大小并去掉 BOM。
fn read_layout_text(path: &Path) -> Result<String, LayoutError> {
    let metadata = std::fs::metadata(path)
        .map_err(|error| LayoutError::new(format!("读不了布局文件 {}：{error}", path.display())))?;
    if metadata.len() > MAX_LAYOUT_BYTES {
        return Err(LayoutError::new(format!(
            "布局文件 {} 太大（{} 字节，上限 {MAX_LAYOUT_BYTES}）",
            path.display(),
            metadata.len()
        )));
    }
    let text = std::fs::read_to_string(path)
        .map_err(|error| LayoutError::new(format!("读不了布局文件 {}：{error}", path.display())))?;
    Ok(text.strip_prefix('\u{feff}').unwrap_or(&text).to_owned())
}

/// 解析 JSON 的纯结构部分；不加载 active_panel 子页面。
fn parse_parts(text: &str) -> Result<(WindowSpec, ParsedNode, bool, Vec<Binding>), LayoutError> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let value: Value = serde_json::from_str(text)
        .map_err(|error| LayoutError::new(format!("不是合法 JSON：{error}")))?;
    let root = value
        .as_object()
        .ok_or_else(|| LayoutError::new("根必须是对象"))?;
    allow_fields(root, "根对象", &["version", "window", "page"])?;
    if let Some(version) = root.get("version").and_then(Value::as_u64)
        && version != 2
    {
        return Err(LayoutError::new(format!(
            "只支持 version: 2（应用布局子集），读到 {version}"
        )));
    }
    let window = root
        .get("window")
        .map(parse_window)
        .transpose()?
        .unwrap_or_else(default_window);
    let page = root
        .get("page")
        .ok_or_else(|| LayoutError::new("缺 page 节点"))?;
    let scroll = page
        .get("scroll")
        .map(|value| {
            value
                .as_bool()
                .ok_or_else(|| LayoutError::new("page.scroll 必须是 true / false"))
        })
        .transpose()?
        .unwrap_or(true);
    let page = parse_node(page)?;
    let mut bindings = Vec::new();
    collect_bindings(&page, &mut bindings);
    Ok((window, page, scroll, bindings))
}

fn node_children(node: &ParsedNode) -> Option<&[ParsedNode]> {
    match &node.node {
        Node::Stack { children, .. }
        | Node::Panel { children, .. }
        | Node::ScrollablePage { children, .. } => Some(children),
        _ => None,
    }
}

fn contains_active_panel(node: &ParsedNode) -> bool {
    if matches!(node.node, Node::ActivePanel(_)) {
        return true;
    }
    node_children(node).is_some_and(|children| children.iter().any(contains_active_panel))
}

fn contains_subpage(node: &ParsedNode) -> bool {
    if matches!(
        &node.node,
        Node::ScrollablePage {
            subpage: Some(_),
            ..
        } | Node::ListBox {
            subpage: Some(_),
            ..
        }
    ) {
        return true;
    }
    node_children(node).is_some_and(|children| children.iter().any(contains_subpage))
}

/// 把 `scrollable_page.subpage` 指向的页面文件展开成容器的唯一子节点。
fn expand_subpages(
    node: &mut ParsedNode,
    root: &LayoutRoot,
    bindings: &mut Vec<Binding>,
    depth: usize,
) -> Result<(), LayoutError> {
    if depth > 8 {
        return Err(LayoutError::new("subpage 嵌套超过 8 层"));
    }
    match &mut node.node {
        Node::ScrollablePage {
            subpage, children, ..
        } if subpage.is_some() => {
            let src = subpage.as_deref().unwrap().to_owned();
            let (text, next_root) = read_child_layout(root, &src)?;
            let (_window, mut page, _scroll, mut sub_bindings) = parse_parts(&text)?;
            expand_subpages(&mut page, &next_root, &mut sub_bindings, depth + 1)?;
            // 子页面根节点占满容器宽度；高度按内容自动。
            page.attrs.width = Some(Dimension::Percent(1.0));
            *children = vec![page];
            *subpage = None;
            bindings.append(&mut sub_bindings);
        }
        Node::ListBox {
            subpage,
            row_template,
            ..
        } if subpage.is_some() => {
            let src = subpage.as_deref().unwrap().to_owned();
            let (text, next_root) = read_child_layout(root, &src)?;
            let (_window, mut page, _scroll, _sub_bindings) = parse_parts(&text)?;
            expand_subpages(&mut page, &next_root, &mut Vec::new(), depth + 1)?;
            page.attrs.width = Some(Dimension::Percent(1.0));
            *row_template = Some(Box::new(page));
            *subpage = None;
        }
        Node::Stack { children, .. }
        | Node::Panel { children, .. }
        | Node::ScrollablePage { children, .. } => {
            for child in children {
                expand_subpages(child, root, bindings, depth)?;
            }
        }
        _ => {}
    }
    Ok(())
}

fn ensure_active_panel_placement(page: &ParsedNode) -> Result<(), LayoutError> {
    fn check(node: &ParsedNode, direct_child: bool) -> Result<(), LayoutError> {
        if let Node::ActivePanel(spec) = &node.node
            && !direct_child
        {
            return Err(LayoutError::new(format!(
                "active_panel {} 必须直接放在页面根节点下",
                spec.name
            )));
        }
        if let Some(children) = node_children(node) {
            for child in children {
                check(child, false)?;
            }
        }
        Ok(())
    }
    if matches!(page.node, Node::ActivePanel(_)) {
        return Err(LayoutError::new("页面根节点不能是 active_panel"));
    }
    if let Some(children) = node_children(page) {
        for child in children {
            check(child, true)?;
        }
    }
    Ok(())
}

fn root_active_panel_specs(page: &ParsedNode) -> Vec<ActivePanelSpec> {
    node_children(page)
        .unwrap_or_default()
        .iter()
        .filter_map(|child| match &child.node {
            Node::ActivePanel(spec) => Some(spec.clone()),
            _ => None,
        })
        .collect()
}

/// 按来源读出子页面文本，并返回该子页面自己的来源。
fn read_child_layout(root: &LayoutRoot, src: &str) -> Result<(String, LayoutRoot), LayoutError> {
    match root {
        LayoutRoot::Disk(base) => {
            let path = base.join(src);
            let text = read_layout_text(&path)?;
            let next = path
                .parent()
                .map(|parent| LayoutRoot::Disk(parent.to_path_buf()));
            Ok((text, next.unwrap_or_else(|| root.clone())))
        }
        LayoutRoot::Embedded(map) => map.get(src).cloned().map_or_else(
            || Err(LayoutError::new(format!("内嵌布局里找不到子页面 {src}"))),
            |text| {
                if text.len() as u64 > MAX_LAYOUT_BYTES {
                    return Err(LayoutError::new(format!(
                        "子页面 {src} 太大（{} 字节，上限 {MAX_LAYOUT_BYTES}）",
                        text.len()
                    )));
                }
                Ok((text, root.clone()))
            },
        ),
    }
}

fn prefix_node(node: &mut ParsedNode, prefix: &str) {
    let name = |value: &mut String| {
        if !value.starts_with(prefix) {
            *value = format!("{prefix}{value}");
        }
    };
    match &mut node.node {
        Node::Button { name: value, .. }
        | Node::TextEdit { name: value, .. }
        | Node::TextBox { name: value, .. }
        | Node::CheckBox { name: value, .. }
        | Node::Switch { name: value, .. }
        | Node::NumericSlideRail { name: value, .. }
        | Node::ButtonSlideRail { name: value, .. }
        | Node::HintBox { name: value, .. }
        | Node::DropDownButton { name: value, .. }
        | Node::Custom { name: value }
        | Node::ListBox { name: value, .. }
        | Node::ScrollablePage { name: value, .. }
        | Node::ComboBox { name: value, .. }
        | Node::CalendarBox { name: value, .. } => name(value),
        Node::RadioButton {
            name: value, group, ..
        } => {
            name(value);
            if !group.starts_with(prefix) {
                *group = format!("{prefix}{group}");
            }
        }
        Node::ActivePanel(spec) => name(&mut spec.name),
        _ => {}
    }
    match &mut node.node {
        Node::ListBox { items, .. } => {
            for item in items {
                if let Some(action) = &mut item.action
                    && !action.starts_with(prefix)
                {
                    *action = format!("{prefix}{action}");
                }
            }
        }
        Node::Stack { children, .. }
        | Node::Panel { children, .. }
        | Node::ScrollablePage { children, .. } => {
            for child in children {
                prefix_node(child, prefix);
            }
        }
        _ => {}
    }
}

impl AppLayout {
    /// 读一份 JSON 布局文件。
    pub fn load(path: impl AsRef<Path>) -> Result<Self, LayoutError> {
        let path = path.as_ref();
        let text = read_layout_text(path)?;
        let (window, page, scroll, bindings) = parse_parts(&text).map_err(|error| {
            LayoutError::new(format!("布局文件 {}：{}", path.display(), error.message))
        })?;
        let base = path
            .parent()
            .map(|parent| LayoutRoot::Disk(parent.to_path_buf()));
        Self::build_from_parts(
            window,
            page,
            scroll,
            bindings,
            base,
            String::new(),
            Rc::new(RefCell::new(HashMap::new())),
            0,
        )
        .map_err(|error| {
            LayoutError::new(format!("布局文件 {}：{}", path.display(), error.message))
        })
    }

    /// 从 JSON 文本解析，子页面 `src` 由 `sources` 的键值表提供。
    ///
    /// 用于 `include_str!` 的内嵌 demo / 单元测试，不读磁盘。
    pub fn parse_with_sources(text: &str, sources: &[(&str, &str)]) -> Result<Self, LayoutError> {
        let (window, page, scroll, bindings) = parse_parts(text)?;
        let map: HashMap<String, String> = sources
            .iter()
            .map(|(name, text)| ((*name).to_owned(), (*text).to_owned()))
            .collect();
        Self::build_from_parts(
            window,
            page,
            scroll,
            bindings,
            Some(LayoutRoot::Embedded(Rc::new(map))),
            String::new(),
            Rc::new(RefCell::new(HashMap::new())),
            0,
        )
    }

    /// 从 JSON 文本解析。
    ///
    /// 含 `active_panel` 的布局必须用 [`AppLayout::load`] 或
    /// [`AppLayout::parse_with_sources`]，因为子页面 `src` 要另行解析。
    pub fn parse(text: &str) -> Result<Self, LayoutError> {
        let (window, page, scroll, bindings) = parse_parts(text)?;
        if contains_active_panel(&page) {
            return Err(LayoutError::new(
                "active_panel 需要从文件加载（src 相对布局文件），请使用 AppLayout::load",
            ));
        }
        if contains_subpage(&page) {
            return Err(LayoutError::new(
                "scrollable_page.subpage 需要从文件加载（路径相对布局文件），请使用 AppLayout::load 或 AppLayout::parse_with_sources",
            ));
        }
        validate_unique_names(&page)?;
        let mut state = LayoutState::default();
        collect_state(&page, &mut state);
        Ok(Self {
            window,
            page,
            state,
            scroll,
            page_scroll: ScrollablePageState::default(),
            custom: Rc::new(RefCell::new(HashMap::new())),
            bindings,
            prefix: String::new(),
            root: None,
            depth: 0,
            host_size: (0.0, 0.0),
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn build_from_parts(
        window: WindowSpec,
        mut page: ParsedNode,
        scroll: bool,
        mut bindings: Vec<Binding>,
        root: Option<LayoutRoot>,
        prefix: String,
        custom: CustomRegistry,
        depth: usize,
    ) -> Result<Self, LayoutError> {
        if depth > 8 {
            return Err(LayoutError::new("active_panel 嵌套超过 8 层"));
        }
        if let Some(root) = &root {
            expand_subpages(&mut page, root, &mut bindings, depth)?;
        } else if contains_subpage(&page) {
            return Err(LayoutError::new(
                "scrollable_page.subpage 需要从文件加载（路径相对布局文件）",
            ));
        }
        if !prefix.is_empty() {
            prefix_node(&mut page, &prefix);
            let label = prefix.trim_end_matches('/');
            for binding in &mut bindings {
                binding.location = format!("子页面 {label} > {}", binding.location);
            }
        }
        ensure_active_panel_placement(&page)?;
        validate_unique_names(&page)?;
        let mut state = LayoutState::default();
        collect_state(&page, &mut state);
        let mut layout = Self {
            window,
            page,
            state,
            scroll,
            page_scroll: ScrollablePageState::default(),
            custom,
            bindings,
            prefix,
            root,
            depth,
            host_size: (0.0, 0.0),
        };
        layout.load_active_panels()?;
        Ok(layout)
    }

    fn load_active_panels(&mut self) -> Result<(), LayoutError> {
        let specs = root_active_panel_specs(&self.page);
        for spec in specs {
            let key = self.qualified(&spec.name);
            let state = self.panel_state_from_spec(&spec)?;
            self.state.panel_order.push(key.clone());
            self.state.panels.insert(key, state);
        }
        Ok(())
    }

    /// 从 JSON 规格加载子页面并生成面板状态；`active_panel` 加载与动态添加共用。
    fn panel_state_from_spec(
        &self,
        spec: &ActivePanelSpec,
    ) -> Result<ActivePanelState, LayoutError> {
        if spec.min_width > spec.max_width.unwrap_or(f32::INFINITY) {
            return Err(LayoutError::new(format!(
                "active_panel {} 的 min_width 大于 max_width",
                spec.name
            )));
        }
        if spec.min_height > spec.max_height.unwrap_or(f32::INFINITY) {
            return Err(LayoutError::new(format!(
                "active_panel {} 的 min_height 大于 max_height",
                spec.name
            )));
        }
        let root = self.root.clone().ok_or_else(|| {
            LayoutError::new(format!(
                "active_panel {} 没有布局文件基准目录，不能用 AppLayout::parse",
                spec.name
            ))
        })?;
        let (text, sub_root) = read_child_layout(&root, &spec.src).map_err(|error| {
            LayoutError::new(format!(
                "active_panel {} 的子页面：{}",
                spec.name, error.message
            ))
        })?;
        let (sub_window, sub_page, sub_scroll, sub_bindings) =
            parse_parts(&text).map_err(|error| {
                LayoutError::new(format!("子页面 {}：{}", spec.name, error.message))
            })?;
        let sub_prefix = format!("{}/", self.qualified(&spec.name));
        let sub = Self::build_from_parts(
            sub_window,
            sub_page,
            sub_scroll,
            sub_bindings,
            Some(sub_root),
            sub_prefix,
            Rc::clone(&self.custom),
            self.depth + 1,
        )?;
        let fallback_title = if !sub.window.title.trim().is_empty() {
            sub.window.title.clone()
        } else {
            spec.name.clone()
        };
        let width = spec
            .width
            .max(spec.min_width)
            .min(spec.max_width.unwrap_or(f32::INFINITY))
            .max(1.0);
        let height = spec
            .height
            .max(spec.min_height)
            .min(spec.max_height.unwrap_or(f32::INFINITY))
            .max(1.0);
        let rect = if spec.collapsed {
            Rect::new(spec.x, spec.y, COLLAPSED_WIDTH, COLLAPSED_HEIGHT)
        } else {
            Rect::new(spec.x, spec.y, width, height)
        };
        Ok(ActivePanelState {
            title_template: spec.title.clone(),
            fallback_title,
            rect,
            expanded_size: (width, height),
            collapsed: spec.collapsed,
            visible: true,
            min_width: spec.min_width.max(1.0),
            min_height: spec.min_height.max(1.0),
            max_width: spec.max_width,
            max_height: spec.max_height,
            layout: Box::new(sub),
            scroll: ScrollablePageState::default(),
            content_ready: !spec.collapsed,
            fade_started: None,
            scroll_restore: None,
            press: None,
            drag: None,
            resize: None,
            animation: None,
        })
    }

    /// 注册一个 `custom` 节点的 Rust 构建器。
    ///
    /// 这是给画布 / 动态内容留的例外：JSON 只写节点位置与名字，具体绘制由后端提供；
    /// 普通控件仍应使用内置节点类型。
    pub fn register_custom(
        &mut self,
        name: impl Into<String>,
        builder: impl Fn(&mut View, &Theme, &Value, &str) -> NodeId + 'static,
    ) {
        let name = format!("{}{}", self.prefix, name.into());
        self.custom.borrow_mut().insert(name, Box::new(builder));
    }

    /// 文件里的窗口属性，转成 [`WindowOptions`]。
    pub fn window(&self) -> WindowOptions {
        let mut options = WindowOptions {
            title: self.window.title.clone(),
            size: self.window.size,
            minimum_width: self.window.minimum_width,
            minimum_height: self.window.minimum_height,
            caption_height: self.window.caption_height,
            corner_radius: self.window.corner_radius,
            show_close: self.window.show_close,
            show_maximize: self.window.show_maximize,
            show_minimize: self.window.show_minimize,
            allow_resize: self.window.allow_resize,
            ..Default::default()
        };
        if self.window.title_bar && options.caption_height.is_none() {
            options.caption_height = Some(36.0);
        }
        options
    }

    /// 每帧调用一次：同步弹出窗、处理本帧全部事件、返回布局控件事件。
    ///
    /// 普通应用用这个入口即可；`sync` / `handle` / `take_events` 留给需要自己拆分流程的场景。
    #[must_use]
    pub fn update(&mut self, ctx: &Context) -> Vec<LayoutEvent> {
        self.host_size = ctx.size();
        self.sync(ctx);
        self.clamp_all_panels();
        for event in ctx.events() {
            self.handle(ctx, event);
        }
        self.sync_hint_boxes(ctx);
        // 事件里刚启动的动画要立刻安排下一帧，否则要等下一次输入 / 重绘才会动。
        if self.has_panel_animation() {
            ctx.request_redraw();
        }
        {
            ctx.set_ime_caret(self.text_caret_area());
            ctx.set_ime_disabled(self.numeric_text_focus());
            if self.has_text_focus() {
                self.sync_text_store();
                ctx.request_redraw_after(Duration::from_millis(500));
            } else {
                crate::text_tsf::clear_focus();
            }
        }
        self.take_events()
    }

    /// 推进 `hint_box` 的悬停 / 淡入淡出；有动画时持续重绘。
    fn sync_hint_boxes(&mut self, ctx: &Context) {
        let Some(theme) = self.state.theme else {
            return;
        };
        let pointer = self.state.pointer;
        let hovered = pointer.and_then(|point| {
            self.state
                .hints
                .iter()
                .find(|(_, hint)| hint.hovered_at(ctx, point))
                .map(|(name, _)| name.clone())
        });
        if let Some(name) = &hovered {
            for (other, hint) in &mut self.state.hints {
                if other != name {
                    hint.close();
                }
            }
        }
        let mut animating = false;
        for (name, hint) in &mut self.state.hints {
            hint.update(ctx, hovered.as_deref() == Some(name), theme);
            animating |= hint.animating();
        }
        if animating {
            ctx.request_redraw();
        }
        for panel in self.state.panels.values_mut() {
            panel.layout.sync_hint_boxes(ctx);
        }
    }

    /// 递归找当前获得焦点的自绘编辑框光标区域（窗口坐标）。
    fn text_caret_area(&self) -> Option<(f32, f32, f32, f32)> {
        if let Some(name) = &self.state.focused_text
            && let Some(state) = self.state.text_edits.get(name)
        {
            // 数字 / 整数范围 / 只读不接输入法：不上报光标（窗口壳会收回 TSF 焦点）。
            if state.ime_off {
                return None;
            }
            if let Some(caret) = state.geometry.layout.borrow().as_ref().map(|l| l.caret) {
                // `TextGeometry` 存的是窗口坐标（taffy 绝对位置），不能再加面板偏移。
                let content = state.geometry.content.get();
                let scroll = state.geometry.scroll.get();
                let scroll_x = state.geometry.scroll_x.get();
                return Some((
                    content.x + caret.x - scroll_x,
                    content.y + caret.y - scroll,
                    2.0,
                    caret.height,
                ));
            }
        }
        self.state
            .panels
            .values()
            .find_map(|panel| panel.layout.text_caret_area())
    }

    /// 递归判断是否有自绘编辑框持有焦点。
    fn has_text_focus(&self) -> bool {
        self.state.focused_text.is_some()
            || self
                .state
                .panels
                .values()
                .any(|panel| panel.layout.has_text_focus())
    }

    /// 指针是否落在某个自绘编辑框里（含子页面）。
    fn has_text_edit_at(&self, point: (f32, f32)) -> bool {
        if self.state.text_edits.values().any(|state| {
            let geometry = &state.geometry;
            contains(geometry.rect.get(), point.0, point.1) && !geometry.on_scrollbar(point)
        }) {
            return true;
        }
        self.state.panels.values().any(|panel| {
            panel.visible
                && !panel.collapsed
                && contains(panel.rect, point.0, point.1)
                && panel.layout.has_text_edit_at(point)
        })
    }

    /// 递归判断当前焦点是否在数字 / 只读编辑框上（窗口壳据此禁用输入法）。
    fn numeric_text_focus(&self) -> bool {
        if let Some(name) = &self.state.focused_text {
            return self
                .state
                .text_edits
                .get(name)
                .is_some_and(|state| state.ime_off);
        }
        self.state
            .panels
            .values()
            .any(|panel| panel.layout.numeric_text_focus())
    }

    /// 把获得焦点的编辑框文本与选区同步给 TSF 文本存储。
    pub(crate) fn sync_text_store(&self) {
        // 对话框里的自绘输入正在用同一个文本存储：主窗口这一帧让位。
        if crate::text_tsf::is_blocked() {
            return;
        }
        if let Some(name) = &self.state.focused_text
            && let Some(state) = self.state.text_edits.get(name)
        {
            let editor = state.editor.borrow();
            let cursor = editor.cursor();
            crate::text_tsf::sync(name, editor.text(), cursor.anchor, cursor.caret);
            drop(editor);
            // 输入法按组合区间起点定位候选窗；这里提供任意位置的光标矩形。
            let geometry = state.geometry.clone();
            crate::text_tsf::set_rect_provider(Some(Box::new(move |byte| {
                let layout = geometry.layout.borrow();
                let layout = layout.as_ref()?;
                let rect = layout.caret_rect_at(byte)?;
                let content = geometry.content.get();
                Some((
                    content.x + rect.x - geometry.scroll_x.get(),
                    content.y + rect.y - geometry.scroll.get(),
                    rect.height,
                ))
            })));
            return;
        }
        for panel in self.state.panels.values() {
            panel.layout.sync_text_store();
        }
    }

    /// 本布局或任意子页面里是否还有面板动画在跑。
    fn has_panel_animation(&self) -> bool {
        self.state.panels.values().any(|panel| {
            panel.animation.is_some()
                || panel.fade_started.is_some()
                || panel.layout.has_panel_animation()
        })
    }

    /// 每帧在 `Application::update` 里、处理事件前调用：推进下拉框 / 日历的弹出窗状态。
    pub fn sync(&mut self, ctx: &Context) {
        for combo in self.state.combos.values_mut() {
            combo.sync(ctx);
        }
        for calendar in self.state.calendars.values_mut() {
            calendar.sync();
        }
        let now = Instant::now();
        let animating = self.finish_panel_animations(now);
        for panel in self.state.panels.values_mut() {
            let host = if panel.collapsed {
                (1.0, 1.0)
            } else {
                (
                    panel.rect.width.max(1.0),
                    (panel.rect.height - HEADER_HEIGHT).max(1.0),
                )
            };
            panel.layout.host_size = host;
            panel.layout.sync(ctx);
            if !panel.collapsed && panel.animation.is_none() {
                panel.layout.clamp_all_panels();
            }
        }
        if animating {
            ctx.request_redraw();
        }
    }

    /// 推进面板动画，返回是否仍有动画在跑。
    fn finish_panel_animations(&mut self, now: Instant) -> bool {
        let mut animating = false;
        for panel in self.state.panels.values_mut() {
            let mut shrink_finished = false;
            if let Some(animation) = &panel.animation {
                if now.duration_since(animation.started) >= animation.duration {
                    shrink_finished = animation.keep_expanded_visual;
                    let fade_content = animation.fade_content;
                    panel.animation = None;
                    panel.content_ready = !panel.collapsed;
                    if fade_content && !panel.collapsed {
                        panel.fade_started = Some(now);
                    }
                } else {
                    animating = true;
                }
            }
            if let Some(started) = panel.fade_started {
                if now.duration_since(started) >= PANEL_CONTENT_FADE {
                    panel.fade_started = None;
                } else {
                    animating = true;
                }
            }
            if shrink_finished
                && panel.collapsed
                && let Some(offset) = panel.scroll_restore.take()
            {
                panel.scroll.offset.set(offset);
            }
        }
        animating
    }

    /// 把这一帧的应用事件转给布局里的复合控件，并收集界面事件。
    ///
    /// 通常由 [`AppLayout::update`] 调用；只有自己拆分同步 / 事件流程时才直接调它。
    pub fn handle(&mut self, ctx: &Context, event: &AppEvent) {
        self.handle_at(ctx, event, (0.0, 0.0), true);
    }

    /// `offset` 是本布局坐标原点相对父布局的偏移；嵌套面板收到的指针事件要换成局部坐标。
    fn handle_at(&mut self, ctx: &Context, event: &AppEvent, offset: (f32, f32), set_cursor: bool) {
        let translated = translate_event(event, -offset.0, -offset.1);
        let event = translated.as_ref().unwrap_or(event);
        match event {
            AppEvent::MouseMoved { x, y } => self.state.pointer = Some((*x, *y)),
            AppEvent::MouseLeft => self.state.pointer = None,
            _ => {}
        }
        if let AppEvent::ButtonSlideRailWheel { name, delta } = event {
            self.wheel_button_slide_rail(name, *delta);
        }
        if self.handle_self_drawn_text(
            ctx.shift_down(),
            ctx.ctrl_down(),
            Some(ctx.hwnd()),
            offset,
            event,
        ) {
            return;
        }
        // 同一时间只保留一个下拉式辅助窗口，避免两个顶层弹出窗互相抢焦点。
        if let AppEvent::DropDownButtonChanged {
            name,
            expanded: true,
        } = event
        {
            for (other, combo) in self.state.combos.iter_mut() {
                if other != name {
                    combo.close();
                }
            }
            for (other, calendar) in self.state.calendars.iter_mut() {
                if other != name {
                    calendar.close();
                }
            }
        }

        self.handle_active_panels(ctx, event, set_cursor);
        for panel in self.state.panels.values_mut() {
            let child_offset = (
                panel.rect.x,
                panel.rect.y + HEADER_HEIGHT - panel.scroll.offset.get(),
            );
            panel.layout.handle_at(ctx, event, child_offset, false);
        }
        if set_cursor
            && let AppEvent::MouseMoved { x, y } = event
            && self.has_text_edit_at((*x, *y))
        {
            // 指针在编辑框内部时统一用 I 型光标；子页面再往后处理也只影响根布局这一次。
            ctx.set_cursor(Some(CursorKind::IBeam));
        }

        let LayoutState {
            combos,
            calendars,
            actions,
            lists,
            rails,
            events,
            ..
        } = &mut self.state;

        for combo in combos.values_mut() {
            combo.handle(ctx, event);
        }
        for calendar in calendars.values_mut() {
            calendar.handle(ctx, event);
        }

        if let AppEvent::RegionClicked(action) = event
            && let Some((name, index)) = actions.get(action).cloned()
        {
            let list = lists.entry(name.clone()).or_default();
            if list.selected != Some(index) {
                list.selected = Some(index);
                events.push(LayoutEvent::ListSelected { name, index });
            }
        }

        if let AppEvent::RegionClicked(action) = event
            && let Some((name, index)) = rail_action(action, rails)
            && let Some(rail) = rails.get_mut(&name)
            && rail.selected != index
        {
            rail.selected = index;
            if let Ok(selected_index) = u16::try_from(index) {
                events.push(LayoutEvent::ButtonSlideRailSelectedIndexChanged {
                    name,
                    selected_index,
                });
            }
        }

        for (name, combo) in combos.iter_mut() {
            if let Some(index) = combo.take_changed() {
                events.push(LayoutEvent::ComboChanged {
                    name: name.clone(),
                    index,
                });
            }
            if let Some(text) = combo.take_text_changed() {
                events.push(LayoutEvent::ComboTextChanged {
                    name: name.clone(),
                    text,
                });
            }
        }
        for (name, calendar) in calendars.iter_mut() {
            if let Some(date) = calendar.take_changed() {
                events.push(LayoutEvent::CalendarChanged {
                    name: name.clone(),
                    date,
                });
            }
        }
    }

    /// 取走上一轮 `handle` 之后累积的控件事件。
    pub fn take_events(&mut self) -> Vec<LayoutEvent> {
        let mut events = std::mem::take(&mut self.state.events);
        for panel in self.state.panels.values_mut() {
            events.extend(panel.layout.take_events());
        }
        events
    }

    /// 右键编辑框：点在选区内保留选区，否则把光标挪到点击处，再弹编辑菜单。
    fn show_text_menu(&mut self, point: (f32, f32), owner: Option<HWND>) -> bool {
        let Some(owner) = owner else {
            return false;
        };
        let found = self
            .state
            .text_edits
            .iter()
            .find(|(_, state)| {
                contains(state.geometry.rect.get(), point.0, point.1)
                    && !state.geometry.on_scrollbar(point)
            })
            .map(|(name, _)| name.clone());
        let Some(name) = found else {
            return false;
        };
        self.focus_text(&name);
        if let Some((editor, geometry)) = self.text_edit_target(&name)
            && let Some(content) = geometry.clamped_content_position(point)
            && let Some(cursor) = geometry
                .layout
                .borrow()
                .as_ref()
                .map(|layout| layout.hit_test(&editor.borrow(), content.0, content.1))
        {
            let mut editor = editor.borrow_mut();
            let selection = editor.cursor().selection();
            if selection.is_empty()
                || cursor.caret < selection.start
                || cursor.caret > selection.end
            {
                editor.set_cursor(cloud_ui_text::Cursor::at(cursor.caret));
            }
        }
        let editor = std::rc::Rc::clone(&self.state.text_edits[&name].editor);
        let (can_undo, can_redo, can_cut, can_paste) = {
            let editor = editor.borrow();
            let password = editor.is_password();
            (
                editor.can_undo(),
                editor.can_redo(),
                !password && editor.cursor().has_selection(),
                !password && crate::clipboard::text(owner).is_some(),
            )
        };
        let Some(action) = crate::text_menu::show(
            owner,
            crate::text_menu::TextMenuState {
                can_undo,
                can_redo,
                can_cut,
                can_paste,
            },
        ) else {
            self.state.caret_epoch = Some(Instant::now());
            return true;
        };
        let changed = {
            let mut editor = editor.borrow_mut();
            match action {
                crate::text_menu::TextMenuAction::Undo => editor.undo(),
                crate::text_menu::TextMenuAction::Redo => editor.redo(),
                crate::text_menu::TextMenuAction::Cut => match editor.cut() {
                    Some(text) => {
                        crate::clipboard::set(owner, &text);
                        true
                    }
                    None => false,
                },
                crate::text_menu::TextMenuAction::Copy => {
                    if let Some(text) = editor.copy() {
                        crate::clipboard::set(owner, text);
                    }
                    false
                }
                crate::text_menu::TextMenuAction::Paste => {
                    crate::clipboard::text(owner).is_some_and(|text| editor.paste(&text))
                }
                crate::text_menu::TextMenuAction::SelectAll => {
                    editor.select_all();
                    false
                }
            }
        };
        if changed {
            self.state.events.push(LayoutEvent::TextChanged {
                name,
                text: editor.borrow().text().to_owned(),
            });
        }
        self.state.caret_epoch = Some(Instant::now());
        true
    }

    /// 键盘菜单键 / Shift+F10：在光标处弹出编辑菜单。
    fn show_text_menu_at_caret(&mut self, name: &str, owner: Option<HWND>) -> bool {
        let Some(owner) = owner else {
            return false;
        };
        let Some((_, geometry)) = self.text_edit_target(name) else {
            return false;
        };
        let Some(caret) = geometry.layout.borrow().as_ref().map(|layout| layout.caret) else {
            return false;
        };
        let content = geometry.content.get();
        let point = (
            content.x + caret.x - geometry.scroll_x.get(),
            content.y + caret.y - geometry.scroll.get(),
        );
        self.show_text_menu(point, Some(owner))
    }

    /// 实验性自绘编辑框：鼠标按下时聚焦并按命中位置放光标。
    fn press_text_edit(&mut self, point: (f32, f32), owner: Option<HWND>, shift: bool) {
        let found = self
            .state
            .text_edits
            .iter()
            .find(|(_, state)| {
                contains(state.geometry.rect.get(), point.0, point.1)
                    && !state.geometry.on_scrollbar(point)
            })
            .map(|(name, _)| name.clone());
        let Some(name) = found else {
            if let Some(previous) = self.state.focused_text.take() {
                self.collapse_selection_on_blur(&previous);
                self.state.caret_epoch = None;
                self.state.events.push(LayoutEvent::TextFocusChanged {
                    name: previous,
                    focused: false,
                });
            }
            self.state.text_drag = None;
            return;
        };
        let was_focused = self.state.focused_text.as_deref() == Some(name.as_str());
        self.focus_text(&name);
        let Some((editor, geometry)) = self.text_edit_target(&name) else {
            return;
        };
        geometry.follow_caret.set(true);
        if let Some(owner) = owner {
            unsafe {
                let _ = SetCapture(owner);
            }
        }
        let Some((x, y)) = geometry.clamped_content_position(point) else {
            return;
        };
        let Some(cursor) = geometry
            .layout
            .borrow()
            .as_ref()
            .map(|layout| layout.hit_test(&editor.borrow(), x, y))
        else {
            return;
        };
        let now = Instant::now();
        let near = self
            .state
            .last_text_click
            .as_ref()
            .is_some_and(|(previous, at, position)| {
                previous == &name
                    && now.duration_since(*at) <= Duration::from_millis(400)
                    && (position.0 - point.0).hypot(position.1 - point.1) < 4.0
            });
        let count = if near {
            self.state.text_click_count.saturating_add(1).min(3)
        } else {
            1
        };
        let shift_extend = shift && was_focused;
        let mut word_anchor = None;
        {
            let mut editor = editor.borrow_mut();
            if shift_extend {
                let anchor = editor.cursor().anchor;
                editor.set_cursor(cloud_ui_text::Cursor::span(anchor, cursor.caret));
            } else if count >= 3 {
                editor.select_all();
            } else {
                editor.set_cursor(cursor);
                if count == 2 {
                    let word = editor.word_at(cursor.caret);
                    if word.start < word.end {
                        word_anchor = Some(word.start);
                    }
                    editor.set_cursor(cloud_ui_text::Cursor::span(word.start, word.end));
                }
            }
        }
        self.state.text_click_count = if shift_extend { 0 } else { count };
        self.state.text_drag = if shift_extend {
            Some(TextDrag {
                name: name.clone(),
                anchor: editor.borrow().cursor().anchor,
                by_word: false,
            })
        } else if count >= 3 {
            None
        } else if count == 2 {
            Some(TextDrag {
                name: name.clone(),
                anchor: word_anchor.unwrap_or(cursor.caret),
                by_word: word_anchor.is_some(),
            })
        } else {
            Some(TextDrag {
                name: name.clone(),
                anchor: editor.borrow().cursor().caret,
                by_word: false,
            })
        };
        self.state.last_text_click = Some((name, now, point));
        self.state.caret_epoch = Some(now);
    }
    fn auto_scroll_text(&mut self, name: &str, point: (f32, f32)) {
        let Some(state) = self.state.text_edits.get(name) else {
            return;
        };
        let content = state.geometry.content.get();
        let step = state
            .geometry
            .layout
            .borrow()
            .as_ref()
            .map_or(16.0, |layout| layout.line_step());
        let mut scroll = state.geometry.scroll.get();
        let mut scroll_x = state.geometry.scroll_x.get();
        if point.1 < content.y {
            scroll -= step;
        } else if point.1 > content.y + content.height {
            scroll += step;
        }
        if point.0 < content.x {
            scroll_x -= 16.0;
        } else if point.0 > content.x + content.width {
            scroll_x += 16.0;
        }
        scroll = scroll.clamp(0.0, state.geometry.scroll_max.get());
        scroll_x = scroll_x.clamp(0.0, state.geometry.scroll_max_x.get());
        if scroll != state.geometry.scroll.get() || scroll_x != state.geometry.scroll_x.get() {
            state.geometry.scroll.set(scroll);
            state.geometry.scroll_x.set(scroll_x);
            state.geometry.follow_caret.set(false);
        }
    }

    fn text_edit_target(
        &self,
        name: &str,
    ) -> Option<(
        std::rc::Rc<std::cell::RefCell<cloud_ui_text::Editor>>,
        std::rc::Rc<crate::view::text_edit::TextGeometry>,
    )> {
        self.state.text_edits.get(name).map(|state| {
            (
                std::rc::Rc::clone(&state.editor),
                std::rc::Rc::clone(&state.geometry),
            )
        })
    }

    /// 失去焦点时按属性决定是否清掉选中文本；光标位置保留。
    fn collapse_selection_on_blur(&mut self, name: &str) {
        let Some(state) = self.state.text_edits.get(name) else {
            return;
        };
        if state.keep_selection_on_blur {
            return;
        }
        let mut editor = state.editor.borrow_mut();
        if editor.cursor().has_selection() {
            let caret = editor.cursor().caret;
            editor.set_cursor(cloud_ui_text::Cursor::at(caret));
        }
    }
    /// 按本帧编辑框顺序找下一个焦点；只有一个时返回 `None`。
    fn cycle_text_focus(&self, current: &str, back: bool) -> Option<String> {
        let order = &self.state.text_order;
        if order.len() < 2 {
            return None;
        }
        let index = order.iter().position(|item| item == current)?;
        let next = if back {
            (index + order.len() - 1) % order.len()
        } else {
            (index + 1) % order.len()
        };
        let next = order[next].clone();
        (next != current).then_some(next)
    }

    fn focus_text(&mut self, name: &str) {
        if self.state.focused_text.as_deref() == Some(name) {
            return;
        }
        if let Some(previous) = self.state.focused_text.replace(name.to_owned()) {
            self.collapse_selection_on_blur(&previous);
            self.state.events.push(LayoutEvent::TextFocusChanged {
                name: previous,
                focused: false,
            });
        }
        self.state.caret_epoch = Some(Instant::now());
        self.state.events.push(LayoutEvent::TextFocusChanged {
            name: name.to_owned(),
            focused: true,
        });
    }

    /// 实验性自绘编辑框：焦点、文本输入与基础编辑键。返回 `true` 表示事件已消费。
    fn handle_self_drawn_text(
        &mut self,
        shift: bool,
        ctrl: bool,
        owner: Option<HWND>,
        offset: (f32, f32),
        event: &AppEvent,
    ) -> bool {
        // 右键菜单在松开时弹：按下时弹会被紧随其后的按钮抬起立即关掉。
        if let AppEvent::MouseButton {
            button: MouseButton::Right,
            pressed: false,
            x,
            y,
        } = event
        {
            let window = (*x + offset.0, *y + offset.1);
            return self.show_text_menu(window, owner);
        }
        if let AppEvent::MouseButton {
            button: MouseButton::Left,
            pressed,
            x,
            y,
        } = event
        {
            let window = (*x + offset.0, *y + offset.1);
            if *pressed {
                self.press_text_edit(window, owner, shift);
            } else {
                let dragging = self.state.text_drag.take().is_some();
                if dragging {
                    unsafe {
                        let _ = ReleaseCapture();
                    }
                }
            }
            return false;
        }
        if let AppEvent::MouseMoved { x, y } = event
            && let Some(drag) = self.state.text_drag.clone()
        {
            let window = (*x + offset.0, *y + offset.1);
            self.auto_scroll_text(&drag.name, window);
            if let Some((editor, geometry)) = self.text_edit_target(&drag.name)
                && let Some(content) = geometry.clamped_content_position(window)
                && let Some(cursor) = geometry
                    .layout
                    .borrow()
                    .as_ref()
                    .map(|layout| layout.hit_test(&editor.borrow(), content.0, content.1))
            {
                geometry.follow_caret.set(true);
                let mut editor = editor.borrow_mut();
                let end = if drag.by_word {
                    let word = editor.word_at(cursor.caret);
                    if cursor.caret >= drag.anchor {
                        word.end.max(cursor.caret)
                    } else {
                        word.start.min(cursor.caret)
                    }
                } else {
                    cursor.caret
                };
                editor.set_cursor(cloud_ui_text::Cursor::span(drag.anchor, end));
                drop(editor);
                self.state.caret_epoch = Some(Instant::now());
            }
            return true;
        }
        if let AppEvent::RegionClicked(name) = event {
            if self.state.text_edits.contains_key(name) {
                if self.state.focused_text.as_deref() != Some(name.as_str()) {
                    if let Some(previous) = self.state.focused_text.replace(name.clone()) {
                        self.collapse_selection_on_blur(&previous);
                        self.state.events.push(LayoutEvent::TextFocusChanged {
                            name: previous,
                            focused: false,
                        });
                    }
                    self.state.events.push(LayoutEvent::TextFocusChanged {
                        name: name.clone(),
                        focused: true,
                    });
                }
            } else if let Some(previous) = self.state.focused_text.take() {
                self.collapse_selection_on_blur(&previous);
                self.state.caret_epoch = None;
                self.state.events.push(LayoutEvent::TextFocusChanged {
                    name: previous,
                    focused: false,
                });
            }
            self.sync_text_store();
            return false;
        }
        if let AppEvent::Focused(false) = event {
            if self.state.text_drag.take().is_some() {
                unsafe {
                    let _ = ReleaseCapture();
                }
            }
            if let Some(name) = self.state.focused_text.clone() {
                self.collapse_selection_on_blur(&name);
            }
        }

        let Some(name) = self.state.focused_text.clone() else {
            return false;
        };
        if let AppEvent::Key { vk, pressed: true } = event
            && *vk == 0x09
            && !ctrl
        {
            let Some(next) = self.cycle_text_focus(&name, shift) else {
                return false;
            };
            self.focus_text(&next);
            if let Some(state) = self.state.text_edits.get(&next) {
                state.editor.borrow_mut().select_all();
                state.geometry.follow_caret.set(true);
            }
            self.state.caret_epoch = Some(Instant::now());
            return true;
        }
        if let AppEvent::Key { vk, pressed: true } = event
            && (*vk == 0x5D || (*vk == 0x79 && shift))
        {
            return self.show_text_menu_at_caret(&name, owner);
        }
        if matches!(
            event,
            AppEvent::Key { pressed: true, .. }
                | AppEvent::Text(_)
                | AppEvent::ImePreedit(_)
                | AppEvent::ImeCommit(_)
                | AppEvent::ImeCancel
                | AppEvent::ImeStore { .. }
                | AppEvent::ImeSelection { .. }
        ) && let Some(state) = self.state.text_edits.get(&name)
        {
            state.geometry.follow_caret.set(true);
        }
        let Some(editor) = self
            .state
            .text_edits
            .get(&name)
            .map(|state| std::rc::Rc::clone(&state.editor))
        else {
            return false;
        };
        let mut changed = false;
        let mut consumed = true;
        {
            let mut editor = editor.borrow_mut();
            match event {
                AppEvent::Text(text) => {
                    changed = editor.insert(text);
                }
                AppEvent::Key { vk, pressed: true } => {
                    let vertical = matches!(*vk, 0x21 | 0x22 | 0x26 | 0x28);
                    if !vertical {
                        self.state.text_edits[&name].vertical_goal.set(None);
                    }
                    match *vk {
                        0x08 if ctrl => changed = editor.delete_word_left(),
                        0x08 => changed = editor.backspace(),
                        0x2E if ctrl => changed = editor.delete_word_right(),
                        0x2E if shift => {
                            if let Some(text) = editor.cut() {
                                if let Some(owner) = owner {
                                    crate::clipboard::set(owner, &text);
                                }
                                changed = true;
                            }
                        }
                        0x2E => changed = editor.delete(),
                        0x0D if self.state.text_edits[&name].multiline => {
                            changed = editor.insert("\n");
                        }
                        0x25 | 0x27 => {
                            let right = *vk == 0x27;
                            let rtl = self.state.text_edits[&name]
                                .geometry
                                .layout
                                .borrow()
                                .as_ref()
                                .is_some_and(|layout| layout.line_is_rtl(layout.caret_line()));
                            editor.move_horizontal(if rtl { !right } else { right }, ctrl, shift);
                        }
                        0x24 if ctrl => editor.move_to(0, shift),
                        0x23 if ctrl => {
                            let len = editor.text().len();
                            editor.move_to(len, shift);
                        }
                        0x24 | 0x23 => {
                            let state = &self.state.text_edits[&name];
                            if let Some(layout) = state.geometry.layout.borrow().as_ref() {
                                let cursor = if *vk == 0x24 {
                                    layout.line_home_cursor(&editor, shift)
                                } else {
                                    layout.line_end_cursor(&editor, shift)
                                };
                                editor.set_cursor(cursor);
                            } else if *vk == 0x24 {
                                editor.move_to(0, shift);
                            } else {
                                let len = editor.text().len();
                                editor.move_to(len, shift);
                            }
                        }
                        0x26 | 0x28 | 0x21 | 0x22 => {
                            let state = &self.state.text_edits[&name];
                            if let Some(layout) = state.geometry.layout.borrow().as_ref() {
                                let goal = state.vertical_goal.get().unwrap_or(layout.caret.x);
                                let line = layout.caret_line();
                                let step = (*vk == 0x21 || *vk == 0x22).then(|| {
                                    (state.geometry.content.get().height / layout.line_step())
                                        .floor()
                                        .max(1.0) as usize
                                });
                                let target = if *vk == 0x26 {
                                    line.saturating_sub(1)
                                } else if *vk == 0x28 {
                                    (line + 1).min(layout.lines.len().saturating_sub(1))
                                } else if *vk == 0x21 {
                                    line.saturating_sub(step.unwrap_or(1))
                                } else {
                                    (line + step.unwrap_or(1))
                                        .min(layout.lines.len().saturating_sub(1))
                                };
                                let cursor = layout.vertical_cursor(&editor, target, goal, shift);
                                editor.set_cursor(cursor);
                                state.vertical_goal.set(Some(goal));
                            }
                        }
                        0x2D if ctrl => {
                            if let Some(text) = editor.copy().map(str::to_owned)
                                && let Some(owner) = owner
                            {
                                crate::clipboard::set(owner, &text);
                            }
                        }
                        0x2D if shift => {
                            if let Some(owner) = owner
                                && let Some(text) = crate::clipboard::text(owner)
                            {
                                changed = editor.paste(&text);
                            }
                        }
                        0x41 if ctrl => editor.select_all(),
                        0x43 if ctrl => {
                            if let Some(text) = editor.copy().map(str::to_owned)
                                && let Some(owner) = owner
                            {
                                crate::clipboard::set(owner, &text);
                            }
                        }
                        0x58 if ctrl => {
                            if let Some(text) = editor.cut() {
                                if let Some(owner) = owner {
                                    crate::clipboard::set(owner, &text);
                                }
                                changed = true;
                            }
                        }
                        0x56 if ctrl => {
                            if let Some(owner) = owner
                                && let Some(text) = crate::clipboard::text(owner)
                            {
                                changed = editor.paste(&text);
                            }
                        }
                        0x5A if ctrl && shift => changed = editor.redo(),
                        0x5A if ctrl => changed = editor.undo(),
                        0x59 if ctrl => changed = editor.redo(),
                        _ => consumed = false,
                    }
                }
                AppEvent::ImePreedit(text) => {
                    // IMM32 交给我们的组合串：先删掉上一版组合串，再当正文插到光标处。
                    // 这样组合串会参与排版，后面的字不会和它重叠。
                    let state = self
                        .state
                        .text_edits
                        .get_mut(&name)
                        .expect("焦点编辑框一定存在");
                    if let Some(range) = state.preedit.take() {
                        editor.set_cursor(cloud_ui_text::Cursor::span(range.start, range.end));
                        editor.delete();
                    }
                    if text.is_empty() {
                        changed = true;
                    } else {
                        let at = editor.cursor().caret;
                        if editor.insert(text) {
                            let end = editor.cursor().caret;
                            state.preedit = Some(at..end);
                            changed = true;
                        }
                    }
                    self.state.events.push(LayoutEvent::TextPreedit {
                        name: name.clone(),
                        text: text.clone(),
                    });
                }
                AppEvent::ImeCommit(text) => {
                    // 组合串被最终文本替换。
                    if let Some(state) = self.state.text_edits.get_mut(&name)
                        && let Some(range) = state.preedit.take()
                    {
                        editor.set_cursor(cloud_ui_text::Cursor::span(range.start, range.end));
                        editor.delete();
                        editor.set_cursor(cloud_ui_text::Cursor::at(range.start));
                    }
                    if !text.is_empty() {
                        changed = editor.insert(text) || changed;
                    }
                }
                AppEvent::ImeStore {
                    name: target,
                    text,
                    anchor,
                    caret,
                } if *target == name && !self.state.text_edits[&name].style.read_only => {
                    changed = editor.set_text(text);
                    if let Some(state) = self.state.text_edits.get_mut(&name) {
                        state.preedit = None;
                    }
                    // 事件里的偏移已经是 UTF-8 字节，直接用。
                    editor.set_cursor(cloud_ui_text::Cursor::span(*anchor, *caret));
                }
                AppEvent::ImeSelection {
                    name: target,
                    anchor,
                    caret,
                } if *target == name => {
                    let text = editor.text().to_owned();
                    let max = text.len();
                    let anchor = (*anchor).min(max);
                    let caret = (*caret).min(max);
                    editor.set_cursor(cloud_ui_text::Cursor::span(anchor, caret));
                }
                AppEvent::ImeCancel => {
                    // 取消组合：删掉当正文插进去的组合串。
                    if let Some(state) = self.state.text_edits.get_mut(&name)
                        && let Some(range) = state.preedit.take()
                    {
                        editor.set_cursor(cloud_ui_text::Cursor::span(range.start, range.end));
                        changed = editor.delete();
                    }
                }
                _ => consumed = false,
            }
        }
        if changed {
            self.state.events.push(LayoutEvent::TextChanged {
                name,
                text: editor.borrow().text().to_owned(),
            });
        }
        if consumed {
            self.state.caret_epoch = Some(Instant::now());
        }
        consumed
    }

    fn handle_active_panels(&mut self, ctx: &Context, event: &AppEvent, set_cursor: bool) {
        match event {
            AppEvent::MouseButton {
                button: MouseButton::Left,
                pressed,
                x,
                y,
            } => {
                if *pressed {
                    self.start_panel_press(*x, *y);
                } else {
                    self.finish_panel_press_at(Some((*x, *y)));
                }
            }
            AppEvent::MouseMoved { x, y } => {
                self.move_panel(*x, *y);
                let cursor = self.panel_cursor(*x, *y);
                if cursor.is_some() || set_cursor {
                    ctx.set_cursor(cursor);
                }
            }
            AppEvent::MouseLeft => {
                if set_cursor {
                    ctx.set_cursor(None);
                }
            }
            AppEvent::Resized { width, height } => {
                self.host_size = (*width, *height);
                self.clamp_all_panels();
            }
            _ => {}
        }
    }

    /// 指针在面板四边 / 四角时返回对应的缩放光标。
    fn panel_cursor(&self, x: f32, y: f32) -> Option<CursorKind> {
        if let Some(panel) = self
            .state
            .panels
            .values()
            .find(|panel| panel.visible && panel.resize.is_some())
        {
            let edges = panel
                .resize
                .as_ref()
                .map(|resize| resize.edges)
                .unwrap_or(ResizeEdges {
                    left: false,
                    right: false,
                    top: false,
                    bottom: false,
                });
            return Some(edge_cursor(edges));
        }
        let panel = self.state.panel_order.iter().rev().find_map(|name| {
            let panel = self.state.panels.get(name)?;
            (panel.visible && contains(panel.rect, x, y)).then_some(panel)
        })?;
        if panel.collapsed {
            return None;
        }
        let edges = resize_edges(panel.rect, x, y);
        if !(edges.left || edges.right || edges.top || edges.bottom) {
            return None;
        }
        Some(edge_cursor(edges))
    }

    fn start_panel_press(&mut self, x: f32, y: f32) {
        let found = self
            .state
            .panel_order
            .iter()
            .rev()
            .find(|name| {
                self.state
                    .panels
                    .get(*name)
                    .is_some_and(|panel| panel.visible && contains(panel.rect, x, y))
            })
            .cloned();
        let Some(name) = found else {
            self.state.focused_panel = None;
            for panel in self.state.panels.values_mut() {
                panel.press = None;
            }
            return;
        };
        let already_top = self
            .state
            .panel_order
            .last()
            .is_some_and(|last| last == &name);
        self.state.panel_order.retain(|other| other != &name);
        self.state.panel_order.push(name.clone());
        self.state.focused_panel = Some(name.clone());
        if !already_top {
            self.state
                .events
                .push(LayoutEvent::ActivePanelLayerChanged { name: name.clone() });
        }
        let Some(panel) = self.state.panels.get_mut(&name) else {
            return;
        };
        panel.press = None;
        panel.drag = None;
        panel.resize = None;
        panel.animation = None;
        panel.fade_started = None;
        panel.content_ready = true;
        if panel.collapsed {
            panel.press = Some(PanelPress {
                start: (x, y),
                mode: PanelPressMode::Capsule,
            });
            return;
        }
        if contains(collapse_button_rect(panel.rect), x, y) {
            panel.press = Some(PanelPress {
                start: (x, y),
                mode: PanelPressMode::Collapse,
            });
            return;
        }
        let edges = resize_edges(panel.rect, x, y);
        if edges.left || edges.right || edges.top || edges.bottom {
            panel.resize = Some(PanelResize {
                start: (x, y),
                origin: panel.rect,
                edges,
            });
            return;
        }
        if y < panel.rect.y + HEADER_HEIGHT {
            panel.press = Some(PanelPress {
                start: (x, y),
                mode: PanelPressMode::Header,
            });
        }
    }

    fn move_panel(&mut self, x: f32, y: f32) {
        let host = self.host_size;
        let Some(name) = self
            .state
            .panels
            .iter()
            .find(|(_, panel)| {
                panel.drag.is_some() || panel.resize.is_some() || panel.press.is_some()
            })
            .map(|(name, _)| name.clone())
        else {
            return;
        };
        let others: Vec<Rect> = self
            .state
            .panels
            .iter()
            .filter(|(other, panel)| panel.visible && other.as_str() != name)
            .map(|(_, panel)| panel.visual_rect(Instant::now()))
            .collect();
        let Some(panel) = self.state.panels.get_mut(&name) else {
            return;
        };
        if !panel.visible {
            panel.press = None;
            panel.drag = None;
            panel.resize = None;
            return;
        }
        if let Some(resize) = panel.resize.as_ref() {
            let origin = resize.origin;
            let start = resize.start;
            let edges = resize.edges;
            panel.rect =
                resize_panel_rect(origin, start, (x, y), edges, PanelLimits::of(panel, host));
            return;
        }
        if let Some(drag) = panel.drag.as_ref() {
            let start = drag.start;
            let origin = drag.origin;
            panel.rect = snap_position(
                clamp_position(
                    Rect::new(
                        origin.0 + (x - start.0),
                        origin.1 + (y - start.1),
                        panel.rect.width,
                        panel.rect.height,
                    ),
                    host,
                ),
                host,
                &others,
            );
            return;
        }
        let Some(press) = panel.press.as_ref() else {
            return;
        };
        if press.mode == PanelPressMode::Collapse {
            return;
        }
        if (x - press.start.0).hypot(y - press.start.1) < DRAG_THRESHOLD {
            return;
        }
        let start = press.start;
        let origin = (panel.rect.x, panel.rect.y);
        panel.press = None;
        panel.drag = Some(PanelDrag {
            start,
            origin,
            moved: true,
        });
        panel.rect = snap_position(
            clamp_position(
                Rect::new(
                    origin.0 + (x - start.0),
                    origin.1 + (y - start.1),
                    panel.rect.width,
                    panel.rect.height,
                ),
                host,
            ),
            host,
            &others,
        );
    }

    #[cfg(test)]
    fn finish_panel_press(&mut self) {
        self.finish_panel_press_at(None);
    }

    fn finish_panel_press_at(&mut self, point: Option<(f32, f32)>) {
        let host = self.host_size;
        let mut changed = Vec::new();
        let mut toggles = Vec::new();
        for (name, panel) in self.state.panels.iter_mut() {
            if let Some(drag) = panel.drag.take()
                && drag.moved
            {
                if let Some(point) = point
                    && (point.0 - drag.start.0).hypot(point.1 - drag.start.1) >= DOCK_MIN_TRAVEL
                    && let Some(docked) = dock_rect(host, point)
                {
                    let old = panel.rect;
                    panel.rect = clamp_panel_rect(docked, PanelLimits::of(panel, host));
                    panel.expanded_size = (panel.rect.width, panel.rect.height);
                    start_panel_animation(panel, old, false, false);
                }
                changed.push((name.clone(), panel.rect, panel.collapsed));
            }
            if panel.resize.take().is_some() {
                changed.push((name.clone(), panel.rect, panel.collapsed));
            }
            if let Some(press) = panel.press.take() {
                match press.mode {
                    PanelPressMode::Capsule => toggles.push((name.clone(), false)),
                    PanelPressMode::Collapse => toggles.push((name.clone(), true)),
                    PanelPressMode::Header => {}
                }
            }
        }
        for (name, rect, collapsed) in changed {
            self.state
                .events
                .push(panel_changed_event(&name, rect, collapsed));
        }
        for (name, collapsed) in toggles {
            self.toggle_collapsed(&name, collapsed, true);
        }
    }

    fn toggle_collapsed(&mut self, name: &str, collapsed: bool, animate: bool) {
        let host = self.host_size;
        let Some(panel) = self.state.panels.get_mut(name) else {
            return;
        };
        if panel.collapsed == collapsed {
            return;
        }
        let old_rect = panel.rect;
        panel.fade_started = None;
        if collapsed {
            panel.expanded_size = (panel.rect.width, panel.rect.height);
            panel.rect = Rect::new(
                panel.rect.x,
                panel.rect.y,
                COLLAPSED_WIDTH,
                COLLAPSED_HEIGHT,
            );
            panel.collapsed = true;
            panel.rect = clamp_position(panel.rect, host);
        } else {
            panel.rect = Rect::new(
                panel.rect.x,
                panel.rect.y,
                panel.expanded_size.0,
                panel.expanded_size.1,
            );
            panel.collapsed = false;
            panel.rect = clamp_panel_rect(panel.rect, PanelLimits::of(panel, host));
        }
        if animate {
            if collapsed {
                panel.scroll_restore = Some(panel.scroll.offset.get());
            } else {
                panel.scroll_restore = None;
                // 展开动画只画外框，动画结束再构建子页面内容。
                panel.content_ready = false;
            }
            start_panel_animation(panel, old_rect, collapsed, !collapsed);
        } else {
            panel.animation = None;
            panel.scroll_restore = None;
            panel.content_ready = !collapsed;
        }
        let rect = panel.rect;
        let collapsed = panel.collapsed;
        self.state
            .events
            .push(panel_changed_event(name, rect, collapsed));
    }

    fn clamp_all_panels(&mut self) {
        let host = self.host_size;
        for panel in self.state.panels.values_mut() {
            if panel.collapsed {
                panel.rect = clamp_position(panel.rect, host);
            } else {
                panel.rect = clamp_panel_rect(panel.rect, PanelLimits::of(panel, host));
            }
        }
    }

    /// ActivePanel 当前可见矩形。
    pub fn active_panel_rect(&self, name: &str) -> Option<(f32, f32, f32, f32)> {
        self.state.panels.get(&self.qualified(name)).map(|panel| {
            (
                panel.rect.x,
                panel.rect.y,
                panel.rect.width,
                panel.rect.height,
            )
        })
    }

    /// 设置 ActivePanel 当前矩形；展开状态下同时更新展开尺寸。
    pub fn set_active_panel_rect(&mut self, name: &str, rect: (f32, f32, f32, f32)) -> bool {
        let host = self.host_size;
        let Some(panel) = self.state.panels.get_mut(&self.qualified(name)) else {
            return false;
        };
        panel.animation = None;
        panel.fade_started = None;
        panel.content_ready = !panel.collapsed;
        if panel.collapsed {
            panel.expanded_size = (rect.2.max(1.0), rect.3.max(1.0));
            panel.rect = clamp_position(
                Rect::new(rect.0, rect.1, COLLAPSED_WIDTH, COLLAPSED_HEIGHT),
                host,
            );
        } else {
            panel.rect = clamp_panel_rect(
                Rect::new(rect.0, rect.1, rect.2.max(1.0), rect.3.max(1.0)),
                PanelLimits::of(panel, host),
            );
            panel.expanded_size = (panel.rect.width, panel.rect.height);
        }
        true
    }

    /// ActivePanel 是否处于收缩状态。
    pub fn active_panel_collapsed(&self, name: &str) -> Option<bool> {
        self.state
            .panels
            .get(&self.qualified(name))
            .map(|panel| panel.collapsed)
    }

    /// 设置 ActivePanel 的收缩状态。
    pub fn set_active_panel_collapsed(&mut self, name: &str, collapsed: bool) -> bool {
        let name = self.qualified(name);
        if !self.state.panels.contains_key(&name) {
            return false;
        }
        self.toggle_collapsed(&name, collapsed, false);
        true
    }

    /// ActivePanel 当前是否可见（标题栏关闭按钮会把它置为不可见）。
    pub fn active_panel_visible(&self, name: &str) -> Option<bool> {
        self.state
            .panels
            .get(&self.qualified(name))
            .map(|panel| panel.visible)
    }

    /// 显示 / 隐藏 ActivePanel；隐藏时保留位置、尺寸与子页面状态。
    pub fn set_active_panel_visible(&mut self, name: &str, visible: bool) -> bool {
        let name = self.qualified(name);
        let Some(panel) = self.state.panels.get_mut(&name) else {
            return false;
        };
        panel.visible = visible;
        panel.press = None;
        panel.drag = None;
        panel.resize = None;
        panel.animation = None;
        panel.fade_started = None;
        panel.content_ready = !panel.collapsed;
        if !visible && self.state.focused_panel.as_deref() == Some(name.as_str()) {
            self.state.focused_panel = None;
        }
        true
    }

    /// 删除一个 ActivePanel；面板不存在时返回 `false`。
    pub fn remove_active_panel(&mut self, name: &str) -> bool {
        let name = self.qualified(name);
        if self.state.panels.remove(&name).is_none() {
            return false;
        }
        self.state.panel_order.retain(|other| other != &name);
        if self.state.focused_panel.as_deref() == Some(name.as_str()) {
            self.state.focused_panel = None;
        }
        true
    }

    /// 运行时新增一个 ActivePanel；`src` 按当前布局的根重新解析。
    pub fn add_active_panel(&mut self, options: ActivePanelOptions) -> Result<(), LayoutError> {
        let spec = options.into_spec();
        let key = self.qualified(&spec.name);
        if self.state.panels.contains_key(&key) {
            return Err(LayoutError::new(format!(
                "active_panel {} 已存在",
                spec.name
            )));
        }
        let state = self.panel_state_from_spec(&spec)?;
        self.state.panels.insert(key.clone(), state);
        self.state.panel_order.push(key);
        Ok(())
    }

    /// 取面板内部的子页面 AppLayout；应用用它按本地名字读写子页面控件。
    pub fn subpage(&self, name: &str) -> Option<&AppLayout> {
        self.state
            .panels
            .get(&self.qualified(name))
            .map(|panel| panel.layout.as_ref())
    }

    /// 取面板内部的子页面 AppLayout（可变）。
    pub fn subpage_mut(&mut self, name: &str) -> Option<&mut AppLayout> {
        let name = self.qualified(name);
        self.state
            .panels
            .get_mut(&name)
            .map(|panel| panel.layout.as_mut())
    }

    /// 导出面板层级与几何快照；可直接序列化保存。
    pub fn panel_snapshot(&self) -> PanelLayoutSnapshot {
        let mut snapshot = PanelLayoutSnapshot {
            order: self.state.panel_order.clone(),
            ..PanelLayoutSnapshot::default()
        };
        for (name, panel) in &self.state.panels {
            snapshot.panels.insert(
                name.clone(),
                PanelSnapshot {
                    x: panel.rect.x,
                    y: panel.rect.y,
                    width: panel.expanded_size.0,
                    height: panel.expanded_size.1,
                    collapsed: panel.collapsed,
                    visible: panel.visible,
                },
            );
            snapshot
                .subpages
                .insert(name.clone(), panel.layout.panel_snapshot());
        }
        snapshot
    }

    /// 应用面板快照；只处理当前仍然存在的面板，未知名字忽略。
    pub fn apply_panel_snapshot(&mut self, snapshot: &PanelLayoutSnapshot) {
        let host = self.host_size;
        for (name, panel) in self.state.panels.iter_mut() {
            if let Some(saved) = snapshot.panels.get(name) {
                panel.animation = None;
                panel.press = None;
                panel.drag = None;
                panel.resize = None;
                panel.expanded_size = (saved.width.max(1.0), saved.height.max(1.0));
                panel.collapsed = saved.collapsed;
                panel.visible = saved.visible;
                panel.content_ready = !saved.collapsed;
                panel.fade_started = None;
                panel.rect = if saved.collapsed {
                    clamp_position(
                        Rect::new(saved.x, saved.y, COLLAPSED_WIDTH, COLLAPSED_HEIGHT),
                        host,
                    )
                } else {
                    clamp_panel_rect(
                        Rect::new(
                            saved.x,
                            saved.y,
                            panel.expanded_size.0,
                            panel.expanded_size.1,
                        ),
                        PanelLimits::of(panel, host),
                    )
                };
            }
            if let Some(sub) = snapshot.subpages.get(name) {
                panel.layout.apply_panel_snapshot(sub);
            }
        }
        let mut order = Vec::with_capacity(self.state.panel_order.len());
        for name in &snapshot.order {
            if self.state.panels.contains_key(name) && !order.contains(name) {
                order.push(name.clone());
            }
        }
        for name in &self.state.panel_order {
            if !order.contains(name) {
                order.push(name.clone());
            }
        }
        self.state.panel_order = order;
        self.state.focused_panel = None;
    }

    fn qualified(&self, name: &str) -> String {
        if name.starts_with(&self.prefix) {
            name.to_owned()
        } else {
            format!("{}{}", self.prefix, name)
        }
    }

    /// 严格校验 `data` 是否覆盖所有 `{{path}}` 绑定，且类型匹配。
    ///
    /// 文本绑定要求字符串，bool 绑定要求布尔值，数字绑定要求数字；缺失也报错。
    /// `build` 在 debug 构建里会做同样校验并断言；启动 / 测试可显式调用它拿到完整错误列表。
    pub fn validate_data(&self, data: &Value) -> Result<(), Vec<BindingError>> {
        let mut seen = HashSet::new();
        let mut errors = Vec::new();
        for binding in &self.bindings {
            if !seen.insert((binding.path.as_str(), binding.kind)) {
                continue;
            }
            let Some(value) = lookup_value(data, &binding.path) else {
                errors.push(BindingError {
                    path: binding.path.clone(),
                    expected: binding.kind.label(),
                    actual: "缺失".to_owned(),
                    location: binding.location.clone(),
                });
                continue;
            };
            let matches = match binding.kind {
                BindingKind::Text => matches!(value, Value::String(_)),
                BindingKind::Bool => matches!(value, Value::Bool(_)),
                BindingKind::Number => matches!(value, Value::Number(_)),
            };
            if !matches {
                errors.push(BindingError {
                    path: binding.path.clone(),
                    expected: binding.kind.label(),
                    actual: value_type(value).to_owned(),
                    location: binding.location.clone(),
                });
            }
        }
        for panel in self.state.panels.values() {
            if let Err(sub_errors) = panel.layout.validate_data(data) {
                errors.extend(sub_errors);
            }
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }

    /// 是否有下拉框 / 日历的辅助窗口开着。
    pub fn popup_open(&self) -> bool {
        self.state.combos.values().any(ComboBox::is_expanded)
            || self.state.calendars.values().any(CalendarBox::is_expanded)
            || self
                .state
                .panels
                .values()
                .any(|panel| panel.layout.popup_open())
    }

    /// `list_box` 当前选中行；控件还没建出来时为 `None`。
    pub fn list_selected(&self, name: &str) -> Option<usize> {
        self.state
            .lists
            .get(&self.qualified(name))
            .and_then(|list| list.selected)
    }

    /// `button_slide_rail` 当前选中项序号（只读）。
    pub fn button_slide_rail_selected_index(&self, name: &str) -> Option<u16> {
        self.state
            .rails
            .get(&self.qualified(name))
            .and_then(|rail| u16::try_from(rail.selected).ok())
    }

    /// `button_slide_rail` 当前选中项文本（只读）。
    pub fn button_slide_rail_selected_item(&self, name: &str) -> Option<String> {
        self.state
            .rails
            .get(&self.qualified(name))
            .and_then(|rail| rail.list.get(rail.selected))
            .cloned()
    }

    /// 滚轮切换按钮滑轨：`delta < 0` 上一项，`delta > 0` 下一项。
    fn wheel_button_slide_rail(&mut self, name: &str, delta: i32) {
        let Some(rail) = self.state.rails.get_mut(name) else {
            return;
        };
        let count = rail.list.len();
        if count == 0 {
            return;
        }
        let next = if delta < 0 {
            rail.selected.saturating_sub(1)
        } else if delta > 0 {
            (rail.selected + 1).min(count - 1)
        } else {
            return;
        };
        if next == rail.selected {
            return;
        }
        rail.selected = next;
        if let Ok(selected_index) = u16::try_from(next) {
            self.state
                .events
                .push(LayoutEvent::ButtonSlideRailSelectedIndexChanged {
                    name: name.to_owned(),
                    selected_index,
                });
        }
    }

    /// `combo_box` 当前选中项；控件还没建出来时为 `None`。
    pub fn combo_selected(&self, name: &str) -> Option<usize> {
        self.state
            .combos
            .get(&self.qualified(name))
            .and_then(ComboBox::selected)
    }

    /// `combo_box` 按钮当前显示的文字。
    pub fn combo_text(&self, name: &str) -> Option<String> {
        self.state
            .combos
            .get(&self.qualified(name))
            .map(|combo| combo.selected_text().to_owned())
    }

    /// `calendar_box` 当前选中日期；控件还没建出来时为 `None`。
    pub fn calendar_selected(&self, name: &str) -> Option<CalendarDate> {
        self.state
            .calendars
            .get(&self.qualified(name))
            .and_then(CalendarBox::selected)
    }

    /// 设置 `list_box` 选中行；找不到控件时返回 `false`。
    pub fn set_list_selected(&mut self, name: &str, index: Option<usize>) -> bool {
        let Some(list) = self.state.lists.get_mut(&self.qualified(name)) else {
            return false;
        };
        list.selected = index;
        true
    }

    /// 设置 `combo_box` 选中项；控件还没建出来时返回 `false`。
    pub fn set_combo_selected(&mut self, name: &str, index: Option<usize>) -> bool {
        let Some(combo) = self.state.combos.get_mut(&self.qualified(name)) else {
            return false;
        };
        combo.set_selected(index);
        true
    }

    /// 设置 `calendar_box` 选中日期；控件还没建出来时返回 `false`。
    pub fn set_calendar_selected(&mut self, name: &str, date: Option<CalendarDate>) -> bool {
        let Some(calendar) = self.state.calendars.get_mut(&self.qualified(name)) else {
            return false;
        };
        calendar.set_selected(date);
        true
    }

    /// `calendar_box` 当前是否处于月份模式；控件还没建出来时为 `None`。
    pub fn calendar_month_mode(&self, name: &str) -> Option<bool> {
        self.state
            .calendars
            .get(&self.qualified(name))
            .map(CalendarBox::month_mode)
    }

    /// 设置 `calendar_box` 的月份模式；控件还没建出来时返回 `false`。
    pub fn set_calendar_month_mode(&mut self, name: &str, month_mode: bool) -> bool {
        let Some(calendar) = self.state.calendars.get_mut(&self.qualified(name)) else {
            return false;
        };
        calendar.set_month_mode(month_mode);
        true
    }

    /// 把 JSON 界面展开到这一帧的 [`View`]。
    ///
    /// `data` 是 `{{...}}` 数据绑定的来源；`maximized` 只影响根背景圆角与标题栏按钮。
    /// 这个入口用一个近似字宽测量模板行；需要精确测量时用 [`Self::build_with_measure`]。
    pub fn build(&mut self, view: &mut View, theme: &Theme, data: &Value, maximized: bool) {
        let mut measure = |text: &str, _slot: FontSlot, size: f32| {
            (text.chars().count() as f32 * size * 0.6, size * 1.25)
        };
        self.build_with_measure(view, theme, data, maximized, &mut measure);
    }

    /// 同 [`Self::build`]，但使用应用提供的文字测量；`list_box.subpage` 行模板按它排版。
    pub fn build_with_measure(
        &mut self,
        view: &mut View,
        theme: &Theme,
        data: &Value,
        maximized: bool,
        measure: &mut dyn FnMut(&str, FontSlot, f32) -> (f32, f32),
    ) {
        self.state.theme = Some(*theme);
        if let Err(errors) = self.validate_data(data) {
            for error in &errors {
                tracing::error!(%error, "布局绑定校验失败");
            }
            debug_assert!(
                errors.is_empty(),
                "布局绑定校验失败：{} 项，首项：{}",
                errors.len(),
                errors[0]
            );
        }
        let radius = if maximized {
            0.0
        } else {
            self.window.corner_radius
        };
        let host = view.size();
        self.host_size = host;
        let host_width = host.0;
        view.background_rounded(theme.background, radius);
        if self.window.title_bar {
            let mut title_style = theme.title_bar();
            if let Some(color) = self.window.minimize_hover_back_color {
                title_style.minimize_hover_background = color;
            }
            if let Some(color) = self.window.minimize_hover_fore_color {
                title_style.minimize_hover_icon = color;
            }
            if let Some(color) = self.window.maximize_hover_back_color {
                title_style.maximize_hover_background = color;
            }
            if let Some(color) = self.window.maximize_hover_fore_color {
                title_style.maximize_hover_icon = color;
            }
            if let Some(color) = self.window.close_hover_back_color {
                title_style.close_hover_background = color;
            }
            if let Some(color) = self.window.close_hover_fore_color {
                title_style.close_hover_icon = color;
            }
            view.title_bar(
                &self.window.title,
                title_style,
                maximized,
                TitleBarButtons {
                    show_minimize: self.window.show_minimize,
                    show_maximize: self.window.show_maximize,
                    show_close: self.window.show_close,
                },
            );
        }
        let custom = self.custom.borrow();
        self.state.text_order.clear();
        if self.scroll {
            let title_height = if self.window.title_bar {
                theme.title_bar().height
            } else {
                0.0
            };
            let viewport = (self.host_size.1 - title_height).max(1.0);
            let style = ScrollablePageStyle {
                height: viewport,
                client_gap: 2.0,
                gap: 0.0,
                scrollbar: true,
                ..ScrollablePageStyle::default()
            };
            let page_state = self.page_scroll.clone();
            view.scrollable_page("$page", style, page_state, |ui| {
                build_node(
                    ui,
                    theme,
                    data,
                    &self.page,
                    &mut self.state,
                    &custom,
                    host_width,
                    None,
                    measure,
                );
            });
        } else {
            build_node(
                view,
                theme,
                data,
                &self.page,
                &mut self.state,
                &custom,
                host_width,
                None,
                measure,
            );
        }

        if self.state.panels.is_empty() {
            return;
        }
        let order = self.state.panel_order.clone();
        let panels = &mut self.state.panels;
        view.overlay_layer(|ui| {
            Self::build_panels(
                ui,
                theme,
                data,
                &custom,
                &order,
                panels,
                (0.0, 0.0),
                measure,
            );
        });
    }

    /// 按顺序构建面板；`origin` 是当前覆盖层的绝对文档坐标原点。
    #[allow(clippy::too_many_arguments)]
    fn build_panels(
        view: &mut View,
        theme: &Theme,
        data: &Value,
        custom: &HashMap<String, CustomBuilder>,
        order: &[String],
        panels: &mut HashMap<String, ActivePanelState>,
        origin: (f32, f32),
        measure: &mut dyn FnMut(&str, FontSlot, f32) -> (f32, f32),
    ) {
        let previous = view.set_overlay_origin(origin);
        for name in order {
            let Some(panel) = panels.get_mut(name) else {
                continue;
            };
            if !panel.visible {
                continue;
            }
            let title = if panel.title_template.trim().is_empty() {
                panel.fallback_title.clone()
            } else {
                resolve(&panel.title_template, data)
            };
            let style = ActivePanelStyle::from_theme(theme, title);
            let now = Instant::now();
            let rect = panel.visual_rect(now);
            let collapsed = panel.visual_collapsed(now);
            let scroll = panel.scroll.clone();
            let scroll_offset = scroll.offset.get();
            let content_ready = panel.content_ready;
            let opacity = panel.content_opacity(now);
            let layout = &mut panel.layout;
            view.active_panel(
                name.clone(),
                style,
                rect,
                collapsed,
                scroll,
                opacity,
                |content| {
                    if !content_ready {
                        return;
                    }
                    let child_origin = (
                        origin.0 + rect.x,
                        origin.1 + rect.y + HEADER_HEIGHT - scroll_offset,
                    );
                    layout.build_page(content, theme, data, custom, child_origin, measure);
                },
            );
        }
        view.set_overlay_origin(previous);
    }

    fn build_page(
        &mut self,
        view: &mut View,
        theme: &Theme,
        data: &Value,
        custom: &HashMap<String, CustomBuilder>,
        origin: (f32, f32),
        measure: &mut dyn FnMut(&str, FontSlot, f32) -> (f32, f32),
    ) {
        self.state.text_order.clear();
        build_node(
            view,
            theme,
            data,
            &self.page,
            &mut self.state,
            custom,
            self.host_size.0,
            None,
            measure,
        );
        if self.state.panels.is_empty() {
            return;
        }
        let order = self.state.panel_order.clone();
        let panels = &mut self.state.panels;
        view.local_overlay_layer(|ui| {
            Self::build_panels(ui, theme, data, custom, &order, panels, origin, measure);
        });
    }
}

impl Drop for AppLayout {
    fn drop(&mut self) {
        for combo in self.state.combos.values_mut() {
            combo.set_enabled(false);
        }
        for calendar in self.state.calendars.values_mut() {
            calendar.set_enabled(false);
        }
        for hint in self.state.hints.values_mut() {
            hint.close();
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn build_node(
    view: &mut View,
    theme: &Theme,
    data: &Value,
    node: &ParsedNode,
    state: &mut LayoutState,
    custom: &HashMap<String, CustomBuilder>,
    host_width: f32,
    default_min_width: Option<f32>,
    measure: &mut dyn FnMut(&str, FontSlot, f32) -> (f32, f32),
) -> NodeId {
    if let Node::ScrollablePage { visible, .. } = &node.node
        && !visible.resolve(data)
    {
        // 不可见的可滚动页面不参与布局：只留一个 0×0 占位，兄弟页面的 flex 尺寸不受影响。
        return view.spacer(0.0, 0.0);
    }
    let id = match &node.node {
        Node::Stack { layout, children } => {
            let layout = layout.resolved(host_width);
            let style = StackStyle {
                gap: layout.gap,
                padding: layout.padding,
            };
            let child_min = if layout.kind == StackKind::Responsive {
                layout.min_item_width
            } else {
                None
            };
            let add = |ui: &mut View| {
                for child in children {
                    build_node(
                        ui, theme, data, child, state, custom, host_width, child_min, measure,
                    );
                }
            };
            match layout.kind {
                StackKind::Flex => view.flex(
                    match layout.direction {
                        Direction::Row => Axis::Row,
                        Direction::Column => Axis::Column,
                    },
                    layout.wrap,
                    layout.justify,
                    layout.align,
                    style,
                    add,
                ),
                StackKind::Responsive => {
                    view.flex(Axis::Row, true, layout.justify, layout.align, style, add)
                }
                StackKind::Grid => view.grid(
                    GridStyle {
                        columns: layout.columns,
                        rows: layout.rows,
                        gap: layout.gap,
                        row_gap: layout.row_gap,
                        column_gap: layout.column_gap,
                        padding: layout.padding,
                    },
                    add,
                ),
            }
        }
        Node::Panel { padding, children } => {
            let mut style = theme.panel();
            if let Some(padding) = padding {
                style.padding = Edges::all(*padding);
            }
            view.panel(style, |ui| {
                for child in children {
                    build_node(
                        ui, theme, data, child, state, custom, host_width, None, measure,
                    );
                }
            })
        }
        Node::Text { text, style } => view.label(resolve(text, data), label_style(theme, *style)),
        Node::TextBlock {
            text,
            style,
            auto_wrap,
            max_lines,
            ellipsis,
        } => {
            let label = label_style(theme, *style);
            view.text_block(
                resolve(text, data),
                TextBlockStyle {
                    size: label.size,
                    slot: label.slot,
                    color: label.color,
                    auto_text_wrapping: *auto_wrap,
                    max_lines: *max_lines,
                    ellipsis: *ellipsis,
                    ..TextBlockStyle::default()
                },
            )
        }
        Node::Button { name, text } => view.button(name, resolve(text, data), theme.button()),
        Node::TextEdit {
            name,
            text,
            text_type,
            read_only,
            integer_range,
            placeholder,
            family,
            ligature,
            max_length,
            keep_selection_on_blur,
            selection_background,
            selection_color,
            opacity,
            line_spacing,
        } => {
            let mut style = TextEditStyle {
                text_type: *text_type,
                ..theme.text_edit()
            };
            style.read_only = *read_only;
            style.integer_range = *integer_range;
            style.placeholder = placeholder.clone();
            style.family = family.clone();
            style.ligature = *ligature;
            style.max_length = *max_length;
            style.keep_selection_on_blur = *keep_selection_on_blur;
            style.selection_background = *selection_background;
            style.selection_color = *selection_color;
            style.opacity = *opacity;
            style.line_spacing = *line_spacing;
            {
                let text = resolve(text, data);
                let (editor, geometry) = state.text_editor(name, &text, &style, false);
                let focused = state.focused_text.as_deref() == Some(name.as_str());
                let caret_visible = state.caret_visible(name);
                view.self_drawn_text_edit(
                    name.clone(),
                    editor,
                    geometry,
                    style,
                    focused,
                    caret_visible,
                    false,
                )
            }
        }
        Node::TextBox {
            name,
            text,
            auto_wrap,
            read_only,
            placeholder,
            family,
            ligature,
            max_length,
            keep_selection_on_blur,
            selection_background,
            selection_color,
            opacity,
            line_spacing,
        } => {
            let mut style = theme.text_box(80.0);
            if let Some(auto_wrap) = auto_wrap {
                style.auto_line_wrap = auto_wrap.resolve(data);
            }
            style.read_only = *read_only;
            style.placeholder = placeholder.clone();
            style.family = family.clone();
            style.ligature = *ligature;
            style.max_length = *max_length;
            style.keep_selection_on_blur = *keep_selection_on_blur;
            style.selection_background = *selection_background;
            style.selection_color = *selection_color;
            style.opacity = *opacity;
            style.line_spacing = *line_spacing;
            {
                let text = resolve(text, data);
                let (editor, geometry) = state.text_editor(name, &text, &style, true);
                let focused = state.focused_text.as_deref() == Some(name.as_str());
                let caret_visible = state.caret_visible(name);
                view.self_drawn_text_edit(
                    name.clone(),
                    editor,
                    geometry,
                    style,
                    focused,
                    caret_visible,
                    true,
                )
            }
        }
        Node::RadioButton {
            name,
            group,
            index,
            value,
            enabled,
        } => {
            let mut style = theme.radio_button();
            style.group = group.clone();
            style.index = *index;
            style.value = value.resolve(data);
            style.enabled = *enabled;
            view.radio_button(name, style)
        }
        Node::CheckBox {
            name,
            value,
            enabled,
        } => {
            let mut style = theme.check_box();
            style.value = value.resolve(data);
            style.enabled = *enabled;
            view.check_box(name, style)
        }
        Node::Switch {
            name,
            value,
            enabled,
        } => {
            let mut style = theme.switch();
            style.value = value.resolve(data);
            style.enabled = *enabled;
            view.switch(name, style)
        }
        Node::NumericSlideRail {
            name,
            width,
            minimum,
            maximum,
            value,
            enabled,
        } => {
            let mut style = theme.numeric_slide_rail();
            style.width = *width;
            style.minimum = *minimum;
            style.maximum = *maximum;
            style.value = value.resolve(data).unwrap_or(*minimum as f32).round() as i64;
            style.enabled = *enabled;
            view.numeric_slide_rail(name, style)
        }
        Node::ButtonSlideRail {
            name,
            list,
            selected,
            border_color,
            back_color,
            slider_color,
            selected_item_color,
            normal_item_color,
        } => {
            let selected = state
                .rails
                .get(name)
                .map_or(*selected, |rail| rail.selected)
                .min(list.len().saturating_sub(1));
            let mut style = theme.button_slide_rail();
            style.list = list.clone();
            style.selected = selected;
            if let Some(color) = border_color {
                style.border_color = *color;
            }
            if let Some(color) = back_color {
                style.back_color = *color;
            }
            style.slider_color = slider_color.unwrap_or(style.border_color);
            if let Some(color) = selected_item_color {
                style.selected_item_color = *color;
            }
            if let Some(color) = normal_item_color {
                style.normal_item_color = *color;
            }
            view.button_slide_rail(name, style)
        }
        Node::HintBox {
            name,
            hint_text,
            text_color,
            text_font,
            shape_color,
        } => {
            let text = resolve(hint_text, data);
            let hint = state
                .hints
                .entry(name.clone())
                .or_insert_with(|| crate::hint_box::HintBox::new(name.clone(), text.clone()));
            hint.set_text(text);
            hint.set_text_style(*text_color, text_font.clone());
            let shape_color = shape_color.unwrap_or(Color::rgb(0x33, 0x33, 0x33));
            crate::hint_box::build_icon(view, name, shape_color)
        }
        Node::DropDownButton {
            name,
            text,
            width,
            editable,
            expanded,
        } => {
            let mut style = theme.drop_down_button();
            style.text = resolve(text, data);
            style.width = *width;
            style.editable = *editable;
            style.expanded = expanded.resolve(data);
            if style.editable {
                let edit_name = format!("{name}/edit");
                let focused = state.focused_text.as_deref() == Some(edit_name.as_str());
                let caret_visible = state.caret_visible(&edit_name);
                let edit_style = TextEditStyle {
                    height: style.height,
                    radius: 0.0,
                    fill: None,
                    border: None,
                    border_width: 0.0,
                    text_color: Some(style.text_color),
                    caret_color: Some(style.text_color),
                    size: style.size,
                    ..TextEditStyle::default()
                };
                let (editor, geometry) =
                    state.text_editor(&edit_name, &style.text, &edit_style, false);
                view.drop_down_button_edit(
                    name.clone(),
                    style,
                    Some(editor),
                    Some(geometry),
                    focused,
                    caret_visible,
                )
            } else {
                view.drop_down_button(name, style)
            }
        }
        Node::FlexSpacer => view.flex_spacer(),
        Node::Custom { name } => {
            if let Some(builder) = custom.get(name) {
                builder(view, theme, data, name)
            } else {
                tracing::warn!(name, "custom 节点没有注册 Rust 构建器，跳过");
                view.spacer(0.0, 0.0)
            }
        }
        Node::ListBox {
            name,
            height,
            items,
            row_template,
            ..
        } => {
            let style = theme.list_box(*height);
            let list_state = state.lists.entry(name.clone()).or_default().clone();
            if let Some(template) = row_template {
                let inset = (style.border_width.max(0.0) + style.content_gap.max(0.0)) * 2.0;
                let row_width = (host_width - inset - 12.0).max(1.0);
                let mut rows = Vec::with_capacity(items.len());
                for (index, item) in items.iter().enumerate() {
                    let row_data = list_row_data(data, name, item, index);
                    let mut row_view = View::new(row_width, 4096.0);
                    row_view.set_dpi((view.scale() * 96.0).round() as u32);
                    let mut row_state = LayoutState::default();
                    let template_id = build_node(
                        &mut row_view,
                        theme,
                        &row_data,
                        template,
                        &mut row_state,
                        custom,
                        row_width,
                        None,
                        measure,
                    );
                    let document = row_view.build(|text, slot, size| measure(text, slot, size));
                    let row_height = row_view
                        .node_rect(template_id)
                        .map_or(32.0, |rect| rect.height.max(1.0));
                    let action = Some(
                        item.action
                            .clone()
                            .unwrap_or_else(|| list_action(name, index)),
                    );
                    rows.push(PrebuiltRow {
                        elements: document.elements,
                        height: row_height,
                        action,
                    });
                }
                view.list_box_rows(name.clone(), style, list_state, rows)
            } else {
                let items: Vec<ListItem> = items
                    .iter()
                    .enumerate()
                    .map(|(index, item)| {
                        let action = item
                            .action
                            .clone()
                            .unwrap_or_else(|| list_action(name, index));
                        let mut built = ListItem::new(resolve(&item.title, data)).action(action);
                        if let Some(detail) = &item.detail {
                            built = built.detail(resolve(detail, data));
                        }
                        built
                    })
                    .collect();
                view.list_box(name, &items, style, list_state)
            }
        }
        Node::ScrollablePage {
            name,
            padding,
            gap,
            client_gap,
            scrollbar,
            visible: _,
            subpage: _,
            children,
        } => {
            let height = match node.attrs.height.as_ref().and_then(|h| h.resolve(data)) {
                Some(ResolvedDimension::Points(points)) => points.max(1.0),
                _ => 200.0,
            };
            let mut style = theme.scrollable_page(height);
            if let Some(padding) = padding {
                style.padding = Edges::all(*padding);
            }
            if let Some(gap) = gap {
                style.gap = *gap;
            }
            if let Some(client_gap) = client_gap {
                style.client_gap = *client_gap;
            }
            if let Some(scrollbar) = scrollbar {
                style.scrollbar = *scrollbar;
            }
            let page_state = state.pages.entry(name.clone()).or_default().clone();
            view.scrollable_page(name, style, page_state, |ui| {
                for child in children {
                    build_node(
                        ui, theme, data, child, state, custom, host_width, None, measure,
                    );
                }
            })
        }
        Node::ComboBox {
            name,
            items,
            selected,
            placeholder,
            width,
            editable,
            max_list_height,
        } => {
            let edit_name = format!("{name}/edit");
            let focused = state.focused_text.as_deref() == Some(edit_name.as_str());
            let caret_visible = state.caret_visible(&edit_name);
            let combo = state.combos.entry(name.clone()).or_insert_with(|| {
                let mut style = ComboBoxStyle {
                    button: theme.drop_down_button(),
                    list: theme.text_list(),
                    theme: *theme,
                    max_list_height: *max_list_height,
                    ..ComboBoxStyle::default()
                };
                style.button.width = *width;
                style.button.editable = *editable;
                let mut combo = ComboBox::new(name.clone(), items.clone(), style);
                combo.set_placeholder(placeholder.clone());
                combo.set_selected(*selected);
                combo
            });
            let style = combo.style_mut();
            style.button = theme.drop_down_button();
            style.button.width = *width;
            style.button.editable = *editable;
            style.list = theme.text_list();
            style.theme = *theme;
            style.max_list_height = *max_list_height;
            let resolved: Vec<String> = items.iter().map(|item| resolve(item, data)).collect();
            if combo.items() != resolved.as_slice() {
                combo.set_items(resolved);
            }
            combo.set_display_state(focused, caret_visible);
            let id = combo.view(view);
            if let Some((editor, geometry, style)) = combo.edit_state() {
                state.register_text_editor(&edit_name, editor, geometry, &style);
            }
            id
        }
        Node::CalendarBox {
            name,
            selected,
            width,
            placeholder,
            month_mode,
        } => {
            let calendar = state.calendars.entry(name.clone()).or_insert_with(|| {
                let mut style = CalendarStyle::from_theme(*theme);
                style.button.width = *width;
                let mut calendar = CalendarBox::new(name.clone(), style);
                calendar.set_placeholder(placeholder.clone());
                calendar.set_selected(*selected);
                calendar.set_month_mode(*month_mode);
                calendar
            });
            let style = calendar.style_mut();
            *style = CalendarStyle::from_theme(*theme);
            style.button.width = *width;
            calendar.view(view)
        }
        Node::Table(spec) => {
            let mut style = TableStyle::new(spec.columns.clone());
            if let Some(row_gap) = spec.row_gap {
                style.row_gap = row_gap;
            }
            if let Some(padding) = spec.padding {
                style.padding = Edges::all(padding);
            }
            if let Some(cell_padding) = spec.cell_padding {
                style.cell_padding = Edges::all(cell_padding);
            }
            style.header_background = spec.header_background.then_some(theme.surface_alt);
            style.separator_color = theme.border;
            if !spec.separator {
                style.separator_thickness = 0.0;
            }
            let table = view.table(style, |table| {
                if !spec.header.is_empty() {
                    table.header(|row| {
                        for cell in &spec.header {
                            add_table_cell(row, cell, theme, data, true);
                        }
                    });
                }
                for (index, cells) in spec.rows.iter().enumerate() {
                    table.row(|row| {
                        for cell in cells {
                            add_table_cell(row, cell, theme, data, false);
                        }
                    });
                    if spec.separator && index + 1 < spec.rows.len() {
                        table.separator();
                    }
                }
            });
            if spec.full_width {
                view.set_width_percent(table, 1.0);
            }
            table
        }
        Node::Spacer => view.spacer(0.0, 0.0),
        Node::ActivePanel(_) => {
            // 由 AppLayout::build 的顶层覆盖层统一构建，不进入普通流。
            view.spacer(0.0, 0.0)
        }
    };
    node.attrs.apply(view, id, data, default_min_width);
    id
}

fn add_table_cell(
    row: &mut crate::view::TableRow<'_>,
    cell: &TableCellSpec,
    theme: &Theme,
    data: &Value,
    header: bool,
) {
    let style = match (cell.style, header) {
        (Some(style), _) => label_style(theme, style),
        (None, true) => theme.muted(),
        (None, false) => theme.label(),
    };
    let text = resolve(&cell.text, data);
    if cell.span > 1 {
        row.cell_span(cell.span, |ui| {
            ui.label(text, style);
        });
    } else {
        row.label(text, style);
    }
}

fn label_style(theme: &Theme, style: TextStyle) -> LabelStyle {
    match style {
        TextStyle::Normal => theme.label(),
        TextStyle::Muted => theme.muted(),
        TextStyle::Title => theme.title(),
    }
}

fn list_action(name: &str, index: usize) -> String {
    format!("{name}#{index}")
}

/// 行模板的每行数据：全局 data + 该行的 title / detail / action / index。
fn list_row_data(data: &Value, name: &str, item: &ListItemSpec, index: usize) -> Value {
    let mut object = match data {
        Value::Object(object) => object.clone(),
        _ => serde_json::Map::new(),
    };
    object.insert(
        "title".to_owned(),
        Value::String(resolve(&item.title, data)),
    );
    object.insert(
        "detail".to_owned(),
        Value::String(
            item.detail
                .as_deref()
                .map_or_else(String::new, |detail| resolve(detail, data)),
        ),
    );
    object.insert(
        "action".to_owned(),
        Value::String(
            item.action
                .clone()
                .unwrap_or_else(|| list_action(name, index)),
        ),
    );
    object.insert("index".to_owned(), Value::from(index));
    Value::Object(object)
}

/// 从 `{name}.button_slide_rail.{index}` 解析按钮滑轨点击；同名前缀取最长的控件名。
fn rail_action(
    action: &str,
    rails: &HashMap<String, ButtonSlideRailState>,
) -> Option<(String, usize)> {
    rails
        .keys()
        .filter_map(|name| {
            let prefix = format!("{name}.button_slide_rail.");
            let index = action.strip_prefix(&prefix)?.parse::<usize>().ok()?;
            Some((name.clone(), index))
        })
        .max_by_key(|(name, _)| name.len())
}

fn contains(rect: Rect, x: f32, y: f32) -> bool {
    x >= rect.x && x < rect.x + rect.width && y >= rect.y && y < rect.y + rect.height
}

fn collapse_button_rect(rect: Rect) -> Rect {
    let size = COLLAPSE_BUTTON;
    Rect::new(
        (rect.x + rect.width - 8.0 - size).max(rect.x),
        rect.y + (HEADER_HEIGHT - size).max(0.0) * 0.5,
        size.min(rect.width),
        size.min(HEADER_HEIGHT),
    )
}

/// 把指针事件平移 `(dx, dy)`；其他事件不需要转换，返回 `None`。
fn translate_event(event: &AppEvent, dx: f32, dy: f32) -> Option<AppEvent> {
    match event {
        AppEvent::MouseMoved { x, y } => Some(AppEvent::MouseMoved {
            x: x + dx,
            y: y + dy,
        }),
        AppEvent::MouseButton {
            button,
            pressed,
            x,
            y,
        } => Some(AppEvent::MouseButton {
            button: *button,
            pressed: *pressed,
            x: x + dx,
            y: y + dy,
        }),
        _ => None,
    }
}

fn edge_cursor(edges: ResizeEdges) -> CursorKind {
    match (edges.left || edges.right, edges.top || edges.bottom) {
        (true, true) => {
            let nwse = (edges.left && edges.top) || (edges.right && edges.bottom);
            if nwse {
                CursorKind::SizeNwse
            } else {
                CursorKind::SizeNesw
            }
        }
        (true, false) => CursorKind::SizeEw,
        (false, true) => CursorKind::SizeNs,
        (false, false) => CursorKind::Arrow,
    }
}

fn resize_edges(rect: Rect, x: f32, y: f32) -> ResizeEdges {
    let left = x - rect.x <= RESIZE_BORDER;
    let right = rect.x + rect.width - x <= RESIZE_BORDER;
    let top = y - rect.y <= RESIZE_BORDER;
    let bottom = rect.y + rect.height - y <= RESIZE_BORDER;
    let corner_left = x - rect.x <= RESIZE_CORNER;
    let corner_right = rect.x + rect.width - x <= RESIZE_CORNER;
    let corner_top = y - rect.y <= RESIZE_CORNER;
    let corner_bottom = rect.y + rect.height - y <= RESIZE_CORNER;
    if (corner_left || corner_right) && (corner_top || corner_bottom) {
        ResizeEdges {
            left: corner_left,
            right: corner_right,
            top: corner_top,
            bottom: corner_bottom,
        }
    } else {
        ResizeEdges {
            left,
            right,
            top,
            bottom,
        }
    }
}

/// 拖动时吸附到窗口四边与附近面板的四条边；距离 `SNAP_DISTANCE` 以内贴齐。
fn snap_position(rect: Rect, host: (f32, f32), others: &[Rect]) -> Rect {
    let mut xs = Vec::new();
    let mut ys = Vec::new();
    if host.0 > 0.0 {
        xs.push(0.0);
        xs.push((host.0 - rect.width).max(0.0));
    }
    if host.1 > 0.0 {
        ys.push(0.0);
        ys.push((host.1 - rect.height).max(0.0));
    }
    // 只有另一个面板在垂直方向接近时才用它的左右边做横向吸附，
    // 水平方向接近时才用它的上下边做纵向吸附；否则隔得很远也会莫名贴过去。
    let reach = SNAP_DISTANCE * 2.0;
    for other in others {
        let near_x = rect.x < other.right() + reach && rect.right() > other.x - reach;
        let near_y = rect.y < other.bottom() + reach && rect.bottom() > other.y - reach;
        if near_y {
            xs.push(other.x);
            xs.push(other.right());
            xs.push(other.x - rect.width);
            xs.push(other.right() - rect.width);
        }
        if near_x {
            ys.push(other.y);
            ys.push(other.bottom());
            ys.push(other.y - rect.height);
            ys.push(other.bottom() - rect.height);
        }
    }
    Rect::new(
        snap_axis(rect.x, &xs),
        snap_axis(rect.y, &ys),
        rect.width,
        rect.height,
    )
}

fn snap_axis(value: f32, candidates: &[f32]) -> f32 {
    let mut best = value;
    let mut best_delta = SNAP_DISTANCE;
    for &candidate in candidates {
        let delta = (candidate - value).abs();
        if delta <= best_delta {
            best = candidate;
            best_delta = delta;
        }
    }
    best
}

/// 拖动结束靠近窗口边缘时停靠：顶部铺满内容区，左右各占半屏。
fn dock_rect(host: (f32, f32), point: (f32, f32)) -> Option<Rect> {
    if host.0 <= 0.0 || host.1 <= 0.0 {
        return None;
    }
    if point.1 <= SNAP_DISTANCE {
        return Some(Rect::new(0.0, 0.0, host.0, host.1));
    }
    let half = (host.0 * 0.5).max(1.0);
    if point.0 <= SNAP_DISTANCE {
        return Some(Rect::new(0.0, 0.0, half, host.1));
    }
    if point.0 >= host.0 - SNAP_DISTANCE {
        return Some(Rect::new(host.0 - half, 0.0, half, host.1));
    }
    None
}

fn clamp_position(rect: Rect, host: (f32, f32)) -> Rect {
    let x = if host.0 > 0.0 {
        rect.x.clamp(0.0, (host.0 - rect.width).max(0.0))
    } else {
        rect.x
    };
    let y = if host.1 > 0.0 {
        rect.y.clamp(0.0, (host.1 - rect.height).max(0.0))
    } else {
        rect.y
    };
    Rect::new(x, y, rect.width, rect.height)
}

fn clamp_panel_rect(rect: Rect, limits: PanelLimits) -> Rect {
    let host = limits.host;
    let limit_w = if host.0 > 0.0 { host.0 } else { f32::INFINITY };
    let limit_h = if host.1 > 0.0 { host.1 } else { f32::INFINITY };
    let max_w = limits
        .max_width
        .unwrap_or(f32::INFINITY)
        .min(limit_w)
        .max(1.0);
    let max_h = limits
        .max_height
        .unwrap_or(f32::INFINITY)
        .min(limit_h)
        .max(1.0);
    let min_w = limits.min_width.min(max_w).max(1.0);
    let min_h = limits.min_height.min(max_h).max(1.0);
    let width = rect.width.clamp(min_w, max_w);
    let height = rect.height.clamp(min_h, max_h);
    let x = if host.0 > 0.0 {
        rect.x.clamp(0.0, (host.0 - width).max(0.0))
    } else {
        rect.x
    };
    let y = if host.1 > 0.0 {
        rect.y.clamp(0.0, (host.1 - height).max(0.0))
    } else {
        rect.y
    };
    Rect::new(x, y, width, height)
}

fn resize_panel_rect(
    origin: Rect,
    start: (f32, f32),
    point: (f32, f32),
    edges: ResizeEdges,
    limits: PanelLimits,
) -> Rect {
    let dx = point.0 - start.0;
    let dy = point.1 - start.1;
    let mut x = if edges.left { origin.x + dx } else { origin.x };
    let mut y = if edges.top { origin.y + dy } else { origin.y };
    let mut width = if edges.left {
        origin.width - dx
    } else if edges.right {
        origin.width + dx
    } else {
        origin.width
    };
    let mut height = if edges.top {
        origin.height - dy
    } else if edges.bottom {
        origin.height + dy
    } else {
        origin.height
    };
    let host = limits.host;
    let limit_w = if host.0 > 0.0 { host.0 } else { f32::INFINITY };
    let limit_h = if host.1 > 0.0 { host.1 } else { f32::INFINITY };
    let max_w = limits
        .max_width
        .unwrap_or(f32::INFINITY)
        .min(limit_w)
        .max(1.0);
    let max_h = limits
        .max_height
        .unwrap_or(f32::INFINITY)
        .min(limit_h)
        .max(1.0);
    let min_w = limits.min_width.min(max_w).max(1.0);
    let min_h = limits.min_height.min(max_h).max(1.0);
    width = width.clamp(min_w, max_w);
    height = height.clamp(min_h, max_h);
    if edges.left {
        x = origin.x + origin.width - width;
    }
    if edges.top {
        y = origin.y + origin.height - height;
    }
    if host.0 > 0.0 {
        if x < 0.0 {
            width += x;
            x = 0.0;
        }
        if x + width > host.0 {
            width = (host.0 - x).max(1.0);
        }
    }
    if host.1 > 0.0 {
        if y < 0.0 {
            height += y;
            y = 0.0;
        }
        if y + height > host.1 {
            height = (host.1 - y).max(1.0);
        }
    }
    Rect::new(x, y, width, height)
}

fn panel_changed_event(name: &str, rect: Rect, collapsed: bool) -> LayoutEvent {
    LayoutEvent::ActivePanelChanged {
        name: name.to_owned(),
        x: rect.x,
        y: rect.y,
        width: rect.width,
        height: rect.height,
        collapsed,
    }
}

fn collect_state(node: &ParsedNode, state: &mut LayoutState) {
    match &node.node {
        Node::ListBox {
            name,
            items,
            selected,
            ..
        } => {
            state
                .lists
                .entry(name.clone())
                .or_insert_with(|| ListBoxState {
                    selected: *selected,
                    ..ListBoxState::default()
                });
            for (index, item) in items.iter().enumerate() {
                let action = item
                    .action
                    .clone()
                    .unwrap_or_else(|| list_action(name, index));
                state.actions.insert(action, (name.clone(), index));
            }
        }
        Node::ButtonSlideRail {
            name,
            list,
            selected,
            ..
        } => {
            let selected = (*selected).min(list.len().saturating_sub(1));
            state
                .rails
                .entry(name.clone())
                .or_insert_with(|| ButtonSlideRailState {
                    selected,
                    list: list.clone(),
                });
        }
        Node::Stack { children, .. }
        | Node::Panel { children, .. }
        | Node::ScrollablePage { children, .. } => {
            for child in children {
                collect_state(child, state);
            }
        }
        _ => {}
    }
}

fn value_type(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "bool",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

fn visit_text_bindings(text: &str, mut visit: impl FnMut(&str)) {
    let mut rest = text;
    while let Some(start) = rest.find("{{") {
        let after = &rest[start + 2..];
        let Some(end) = after.find("}}") else {
            break;
        };
        let path = after[..end].trim();
        if !path.is_empty() {
            visit(path);
        }
        rest = &after[end + 2..];
    }
}

fn collect_text_bindings(text: &str, location: String, bindings: &mut Vec<Binding>) {
    visit_text_bindings(text, |path| {
        bindings.push(Binding {
            path: path.to_owned(),
            kind: BindingKind::Text,
            location: location.clone(),
        });
    });
}

fn collect_bool_binding(value: &BoolSpec, location: String, bindings: &mut Vec<Binding>) {
    if let BoolSpec::Binding(path) = value {
        bindings.push(Binding {
            path: path.clone(),
            kind: BindingKind::Bool,
            location,
        });
    }
}

fn collect_number_binding(value: &NumberSpec, location: String, bindings: &mut Vec<Binding>) {
    if let NumberSpec::Binding(path) = value {
        bindings.push(Binding {
            path: path.clone(),
            kind: BindingKind::Number,
            location,
        });
    }
}

fn collect_bindings(node: &ParsedNode, bindings: &mut Vec<Binding>) {
    for (field, dimension) in [("width", &node.attrs.width), ("height", &node.attrs.height)] {
        if let Some(Dimension::Binding(path)) = dimension {
            bindings.push(Binding {
                path: path.clone(),
                kind: BindingKind::Number,
                location: format!("控件尺寸 {field}"),
            });
        }
    }
    match &node.node {
        Node::Stack { children, .. } | Node::Panel { children, .. } => {
            for child in children {
                collect_bindings(child, bindings);
            }
        }
        Node::Text { text, .. } => collect_text_bindings(text, "label".to_owned(), bindings),
        Node::TextBlock { text, .. } => {
            collect_text_bindings(text, "text_block".to_owned(), bindings);
        }
        Node::Button { name, text } => {
            collect_text_bindings(text, format!("button {name}"), bindings);
        }
        Node::TextEdit { name, text, .. } => {
            collect_text_bindings(text, format!("text_edit {name}"), bindings);
        }
        Node::TextBox {
            name,
            text,
            auto_wrap,
            ..
        } => {
            collect_text_bindings(text, format!("text_box {name}"), bindings);
            if let Some(auto_wrap) = auto_wrap {
                collect_bool_binding(auto_wrap, format!("text_box {name}.auto_wrap"), bindings);
            }
        }
        Node::RadioButton { name, value, .. } => {
            collect_bool_binding(value, format!("radio_button {name}.value"), bindings);
        }
        Node::CheckBox { name, value, .. } => {
            collect_bool_binding(value, format!("check_box {name}.value"), bindings);
        }
        Node::Switch { name, value, .. } => {
            collect_bool_binding(value, format!("switch {name}.value"), bindings);
        }
        Node::NumericSlideRail { name, value, .. } => {
            collect_number_binding(value, format!("numeric_slide_rail {name}.value"), bindings);
        }
        Node::DropDownButton {
            name,
            text,
            expanded,
            ..
        } => {
            collect_text_bindings(text, format!("drop_down_button {name}"), bindings);
            collect_bool_binding(
                expanded,
                format!("drop_down_button {name}.expanded"),
                bindings,
            );
        }
        Node::ListBox { name, items, .. } => {
            for (index, item) in items.iter().enumerate() {
                collect_text_bindings(
                    &item.title,
                    format!("list_box {name}.items[{index}].title"),
                    bindings,
                );
                if let Some(detail) = &item.detail {
                    collect_text_bindings(
                        detail,
                        format!("list_box {name}.items[{index}].detail"),
                        bindings,
                    );
                }
            }
        }
        Node::ScrollablePage {
            name,
            visible,
            children,
            ..
        } => {
            collect_bool_binding(visible, format!("scrollable_page {name}.visible"), bindings);
            for child in children {
                collect_bindings(child, bindings);
            }
        }
        Node::ComboBox { name, items, .. } => {
            for (index, item) in items.iter().enumerate() {
                collect_text_bindings(item, format!("combo_box {name}.items[{index}]"), bindings);
            }
        }
        Node::CalendarBox { .. } => {}
        Node::ButtonSlideRail { .. } => {}
        Node::HintBox {
            name, hint_text, ..
        } => {
            collect_text_bindings(hint_text, format!("hint_box {name}"), bindings);
        }
        Node::Table(table) => {
            for (index, cell) in table.header.iter().enumerate() {
                collect_text_bindings(&cell.text, format!("table.header[{index}]"), bindings);
            }
            for (row, cells) in table.rows.iter().enumerate() {
                for (column, cell) in cells.iter().enumerate() {
                    collect_text_bindings(
                        &cell.text,
                        format!("table.rows[{row}][{column}]"),
                        bindings,
                    );
                }
            }
        }
        Node::Custom { .. } | Node::FlexSpacer | Node::Spacer => {}
        Node::ActivePanel(spec) => {
            if !spec.title.trim().is_empty() {
                collect_text_bindings(&spec.title, format!("active_panel {}", spec.name), bindings);
            }
        }
    }
}

fn validate_unique_names(node: &ParsedNode) -> Result<(), LayoutError> {
    fn walk(
        node: &ParsedNode,
        names: &mut HashSet<String>,
        radios: &mut HashMap<(String, u64), String>,
    ) -> Result<(), LayoutError> {
        let name = match &node.node {
            Node::ListBox { name, .. }
            | Node::ScrollablePage { name, .. }
            | Node::ComboBox { name, .. }
            | Node::CalendarBox { name, .. }
            | Node::ButtonSlideRail { name, .. }
            | Node::HintBox { name, .. }
            | Node::ActivePanel(ActivePanelSpec { name, .. })
            | Node::Custom { name } => Some(name),
            _ => None,
        };
        if let Some(name) = name
            && !names.insert(name.clone())
        {
            return Err(LayoutError::new(format!(
                "控件名 {name} 重复（list_box / scrollable_page / combo_box / calendar_box / custom 必须唯一）"
            )));
        }
        if let Node::RadioButton {
            name, group, index, ..
        } = &node.node
            && let Some(previous) = radios.insert((group.clone(), *index), name.clone())
        {
            return Err(LayoutError::new(format!(
                "单选按钮 {name} 与 {previous} 的 group `{group}` / index {index} 重复"
            )));
        }
        match &node.node {
            Node::Stack { children, .. }
            | Node::Panel { children, .. }
            | Node::ScrollablePage { children, .. } => {
                for child in children {
                    walk(child, names, radios)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    walk(node, &mut HashSet::new(), &mut HashMap::new())
}

fn default_window() -> WindowSpec {
    WindowSpec {
        title: "CloudUI".to_owned(),
        size: (800.0, 600.0),
        title_bar: true,
        caption_height: None,
        corner_radius: 12.0,
        show_close: true,
        show_maximize: true,
        show_minimize: true,
        allow_resize: true,
        minimum_width: None,
        minimum_height: None,
        close_hover_back_color: None,
        close_hover_fore_color: None,
        minimize_hover_back_color: None,
        minimize_hover_fore_color: None,
        maximize_hover_back_color: None,
        maximize_hover_fore_color: None,
    }
}

/// 窗口可选的尺寸属性：缺省或 `null` 表示空；写了必须是正数。
fn window_size_attr(
    object: &serde_json::Map<String, Value>,
    key: &str,
) -> Result<Option<f32>, LayoutError> {
    let Some(value) = object.get(key) else {
        return Ok(None);
    };
    if value.is_null() {
        return Ok(None);
    }
    let size = number(value, &format!("window.{key}"))?;
    if size <= 0.0 {
        return Err(LayoutError::new(format!("window.{key} 必须是正数")));
    }
    Ok(Some(size))
}

fn parse_window(value: &Value) -> Result<WindowSpec, LayoutError> {
    let object = value
        .as_object()
        .ok_or_else(|| LayoutError::new("window 必须是对象"))?;
    allow_fields(
        object,
        "window",
        &[
            "title",
            "size",
            "title_bar",
            "caption_height",
            "corner_radius",
            "show_close",
            "show_maximize",
            "show_minimize",
            "allow_resize",
            "minimum_width",
            "minimum_height",
            "close_hover_back_color",
            "close_hover_fore_color",
            "minimize_hover_back_color",
            "minimize_hover_fore_color",
            "maximize_hover_back_color",
            "maximize_hover_fore_color",
        ],
    )?;
    let title = object
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or("CloudUI")
        .to_owned();
    let size = match object.get("size") {
        None => (800.0, 600.0),
        Some(value) => {
            let array = value
                .as_array()
                .filter(|array| array.len() == 2)
                .ok_or_else(|| LayoutError::new("window.size 必须是 [宽, 高]"))?;
            let width = number(&array[0], "window.size[0]")?;
            let height = number(&array[1], "window.size[1]")?;
            if width <= 0.0 || height <= 0.0 {
                return Err(LayoutError::new("window.size 必须是正数"));
            }
            (width, height)
        }
    };
    let title_bar = object
        .get("title_bar")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let caption_height = object
        .get("caption_height")
        .map(|value| number(value, "window.caption_height"))
        .transpose()?;
    let corner_radius = object
        .get("corner_radius")
        .map(|value| number(value, "window.corner_radius"))
        .transpose()?
        .unwrap_or(12.0);
    Ok(WindowSpec {
        title,
        size,
        title_bar,
        caption_height,
        corner_radius,
        show_close: required_bool(object, "show_close", "window.show_close")?,
        show_maximize: required_bool(object, "show_maximize", "window.show_maximize")?,
        show_minimize: required_bool(object, "show_minimize", "window.show_minimize")?,
        allow_resize: required_bool(object, "allow_resize", "window.allow_resize")?,
        minimum_width: window_size_attr(object, "minimum_width")?,
        minimum_height: window_size_attr(object, "minimum_height")?,
        close_hover_back_color: color_attr(object, "close_hover_back_color")?,
        close_hover_fore_color: color_attr(object, "close_hover_fore_color")?,
        minimize_hover_back_color: color_attr(object, "minimize_hover_back_color")?,
        minimize_hover_fore_color: color_attr(object, "minimize_hover_fore_color")?,
        maximize_hover_back_color: color_attr(object, "maximize_hover_back_color")?,
        maximize_hover_fore_color: color_attr(object, "maximize_hover_fore_color")?,
    })
}

fn parse_node(value: &Value) -> Result<ParsedNode, LayoutError> {
    let object = value
        .as_object()
        .ok_or_else(|| LayoutError::new("节点必须是对象"))?;
    let kind = object.get("type").and_then(Value::as_str).unwrap_or("stem");
    let allow_common = kind != "active_panel";
    let allowed: Option<&[&str]> = match kind {
        "page" | "stem" => Some(&["type", "layout", "padding", "children", "scroll"]),
        "panel" => Some(&["type", "padding", "children"]),
        "text" | "label" => Some(&["type", "text", "style"]),
        "text_block" => Some(&[
            "type",
            "text",
            "style",
            "auto_wrap",
            "max_lines",
            "ellipsis",
        ]),
        "text_button" | "button" => Some(&["type", "name", "text"]),
        "text_edit" => Some(&[
            "type",
            "name",
            "text",
            "text_type",
            "read_only",
            "integer_range",
            "placeholder",
            "font_family",
            "ligature",
            "max_length",
            "keep_selection_on_blur",
            "selection_background",
            "selection_color",
            "opacity",
            "line_spacing",
        ]),
        "text_box" => Some(&[
            "type",
            "name",
            "text",
            "height",
            "auto_wrap",
            "read_only",
            "placeholder",
            "font_family",
            "ligature",
            "max_length",
            "keep_selection_on_blur",
            "selection_background",
            "selection_color",
            "opacity",
            "line_spacing",
        ]),
        "list_box" => Some(&["type", "name", "height", "items", "selected", "subpage"]),
        "scrollable_page" => Some(&[
            "type",
            "name",
            "height",
            "padding",
            "gap",
            "client_gap",
            "scrollbar",
            "visible",
            "subpage",
            "children",
        ]),
        "combo_box" | "combobox" | "combo" => Some(&[
            "type",
            "name",
            "items",
            "selected",
            "placeholder",
            "width",
            "editable",
            "max_list_height",
        ]),
        "calendar_box" | "calendar" => Some(&[
            "type",
            "name",
            "selected",
            "width",
            "placeholder",
            "month_mode",
        ]),
        "active_panel" => Some(&[
            "type",
            "name",
            "title",
            "src",
            "x",
            "y",
            "width",
            "height",
            "min_width",
            "min_height",
            "max_width",
            "max_height",
            "collapsed",
        ]),
        "table" => Some(&[
            "type",
            "columns",
            "header",
            "rows",
            "row_gap",
            "padding",
            "cell_padding",
            "header_background",
            "separator",
            "full_width",
        ]),
        "radio_button" | "radio" => Some(&["type", "name", "group", "index", "value", "enabled"]),
        "check_box" | "checkbox" => Some(&["type", "name", "value", "enabled"]),
        "switch" => Some(&["type", "name", "value", "enabled"]),
        "numeric_slide_rail" | "slide_rail" => Some(&[
            "type", "name", "width", "minimum", "maximum", "value", "enabled",
        ]),
        "button_slide_rail" => Some(&[
            "type",
            "name",
            "list",
            "selected",
            "border_color",
            "back_color",
            "slider_color",
            "selected_item_color",
            "normal_item_color",
        ]),
        "hint_box" => Some(&[
            "type",
            "name",
            "hint_text",
            "text",
            "hint_text_color",
            "hint_text_font",
            "shape_color",
        ]),
        "drop_down_button" | "dropdown_button" => {
            Some(&["type", "name", "text", "width", "editable", "expanded"])
        }
        "flex_spacer" => Some(&["type"]),
        "custom" => Some(&["type", "name"]),
        "spacer" => Some(&["type", "width", "height"]),
        _ => None,
    };
    if let Some(allowed) = allowed {
        allow_node_fields(object, kind, allowed, allow_common)?;
    }
    let attrs = if allow_common {
        parse_layout_attrs(object)?
    } else {
        LayoutAttrs::default()
    };
    let node = match kind {
        "page" | "stem" => parse_stack(object),
        "panel" => parse_panel(object),
        "text" | "label" => {
            let text = object
                .get("text")
                .and_then(Value::as_str)
                .ok_or_else(|| LayoutError::new("text / label 节点缺 text"))?;
            Ok(Node::Text {
                text: text.to_owned(),
                style: parse_text_style(object, "text")?,
            })
        }
        "text_button" | "button" => {
            let name = required_name(object)?;
            let text = object
                .get("text")
                .and_then(Value::as_str)
                .ok_or_else(|| LayoutError::new("text_button 缺 text"))?;
            Ok(Node::Button {
                name,
                text: text.to_owned(),
            })
        }
        "text_edit" => {
            let name = required_name(object)?;
            let text = object
                .get("text")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            Ok(Node::TextEdit {
                name,
                text,
                text_type: text_type_attr(object)?,
                read_only: bool_attr(object, "read_only")?,
                integer_range: integer_range_attr(object)?,
                placeholder: object
                    .get("placeholder")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned(),
                family: font_family_attr(object)?,
                ligature: bool_attr_or(object, "ligature", false)?,
                max_length: max_length_attr(object)?,
                keep_selection_on_blur: bool_attr(object, "keep_selection_on_blur")?,
                selection_background: color_attr(object, "selection_background")?,
                selection_color: color_attr(object, "selection_color")?,
                opacity: opacity_attr(object)?,
                line_spacing: line_spacing_attr(object)?,
            })
        }
        "text_box" => {
            let name = required_name(object)?;
            let text = object
                .get("text")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            let auto_wrap = object
                .get("auto_wrap")
                .map(|value| parse_bool_spec(value, "text_box.auto_wrap"))
                .transpose()?;
            Ok(Node::TextBox {
                name,
                text,
                auto_wrap,
                read_only: bool_attr(object, "read_only")?,
                placeholder: object
                    .get("placeholder")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned(),
                family: font_family_attr(object)?,
                ligature: bool_attr_or(object, "ligature", false)?,
                max_length: max_length_attr(object)?,
                keep_selection_on_blur: bool_attr(object, "keep_selection_on_blur")?,
                selection_background: color_attr(object, "selection_background")?,
                selection_color: color_attr(object, "selection_color")?,
                opacity: opacity_attr(object)?,
                line_spacing: line_spacing_attr(object)?,
            })
        }
        "text_block" => {
            let text = object
                .get("text")
                .and_then(Value::as_str)
                .ok_or_else(|| LayoutError::new("text_block 缺 text"))?;
            let style = parse_text_style(object, "text_block")?;
            let auto_wrap = object
                .get("auto_wrap")
                .and_then(Value::as_bool)
                .unwrap_or(true);
            let max_lines = object.get("max_lines").and_then(Value::as_u64).unwrap_or(0) as usize;
            let ellipsis = object
                .get("ellipsis")
                .and_then(Value::as_bool)
                .unwrap_or(true);
            Ok(Node::TextBlock {
                text: text.to_owned(),
                style,
                auto_wrap,
                max_lines,
                ellipsis,
            })
        }
        "list_box" => parse_list_box(object),
        "scrollable_page" => parse_scrollable_page(object),
        "combo_box" | "combobox" | "combo" => parse_combo_box(object),
        "calendar_box" | "calendar" => parse_calendar_box(object),
        "active_panel" => parse_active_panel(object),
        "table" => parse_table(object),
        "radio_button" | "radio" => parse_radio_button(object),
        "check_box" | "checkbox" => parse_check_box(object),
        "switch" => parse_switch(object),
        "numeric_slide_rail" | "slide_rail" => parse_slide_rail(object),
        "button_slide_rail" => parse_button_slide_rail(object),
        "hint_box" => parse_hint_box(object),
        "drop_down_button" | "dropdown_button" => parse_drop_down_button(object),
        "flex_spacer" => Ok(Node::FlexSpacer),
        "custom" => {
            let name = required_name(object)?;
            Ok(Node::Custom { name })
        }
        "spacer" => Ok(Node::Spacer),
        other => Err(LayoutError::new(format!(
            "不支持的节点类型 {other}（支持 page / stem / panel / text / label / text_block / text_button / button / text_edit / text_box / radio_button / check_box / switch / numeric_slide_rail / button_slide_rail / hint_box / drop_down_button / list_box / scrollable_page / combo_box / calendar_box / table / active_panel / flex_spacer / custom / spacer）"
        ))),
    }?;
    Ok(ParsedNode { attrs, node })
}

fn allow_fields(
    object: &serde_json::Map<String, Value>,
    node: &str,
    allowed: &[&str],
) -> Result<(), LayoutError> {
    for key in object.keys() {
        if !allowed.contains(&key.as_str()) {
            return Err(LayoutError::new(format!(
                "{node} 不支持字段 {key}（支持：{}）",
                allowed.join(" / ")
            )));
        }
    }
    Ok(())
}

fn parse_text_style(
    object: &serde_json::Map<String, Value>,
    node: &str,
) -> Result<TextStyle, LayoutError> {
    Ok(match object.get("style").and_then(Value::as_str) {
        None | Some("normal") => TextStyle::Normal,
        Some("muted") => TextStyle::Muted,
        Some("title") => TextStyle::Title,
        Some(other) => {
            return Err(LayoutError::new(format!(
                "{node}.style 只支持 normal / muted / title，读到 {other}"
            )));
        }
    })
}

fn parse_list_box(object: &serde_json::Map<String, Value>) -> Result<Node, LayoutError> {
    let name = required_name(object)?;
    let height = optional_number(object, "height")?.unwrap_or(160.0);
    let items = object
        .get("items")
        .and_then(Value::as_array)
        .ok_or_else(|| LayoutError::new("list_box 缺 items 数组"))?;
    let mut parsed = Vec::with_capacity(items.len());
    for (index, item) in items.iter().enumerate() {
        let field = format!("list_box.items[{index}]");
        match item {
            Value::String(text) => parsed.push(ListItemSpec {
                title: text.clone(),
                detail: None,
                action: None,
            }),
            Value::Object(item) => {
                allow_fields(item, &field, &["title", "text", "detail", "action"])?;
                let title = item
                    .get("title")
                    .or_else(|| item.get("text"))
                    .and_then(Value::as_str)
                    .ok_or_else(|| LayoutError::new(format!("{field} 缺 title")))?;
                let detail = item.get("detail").and_then(Value::as_str);
                let action = item
                    .get("action")
                    .and_then(Value::as_str)
                    .filter(|action| !action.is_empty());
                parsed.push(ListItemSpec {
                    title: title.to_owned(),
                    detail: detail.map(str::to_owned),
                    action: action.map(str::to_owned),
                });
            }
            _ => {
                return Err(LayoutError::new(format!(
                    "{field} 必须是字符串或 {{ title, detail?, action? }} 对象"
                )));
            }
        }
    }
    let selected = optional_index(object, "selected")?;
    let subpage = object
        .get("subpage")
        .map(|value| {
            value
                .as_str()
                .map(str::to_owned)
                .ok_or_else(|| LayoutError::new("list_box.subpage 必须是文件路径字符串"))
        })
        .transpose()?;
    Ok(Node::ListBox {
        name,
        height,
        items: parsed,
        selected,
        subpage,
        row_template: None,
    })
}

fn parse_scrollable_page(object: &serde_json::Map<String, Value>) -> Result<Node, LayoutError> {
    let name = required_name(object)?;
    let padding = optional_number(object, "padding")?;
    let gap = optional_number(object, "gap")?;
    let client_gap = optional_number(object, "client_gap")?;
    let scrollbar = object.get("scrollbar").and_then(Value::as_bool);
    let visible = bool_spec_or(object, "visible", true)?;
    let subpage = object
        .get("subpage")
        .map(|value| {
            value
                .as_str()
                .map(str::to_owned)
                .ok_or_else(|| LayoutError::new("scrollable_page.subpage 必须是文件路径字符串"))
        })
        .transpose()?;
    let children = if object.get("children").is_some() {
        parse_children(object)?
    } else {
        Vec::new()
    };
    if subpage.is_some() && !children.is_empty() {
        return Err(LayoutError::new(
            "scrollable_page 不能同时写 children 和 subpage；页面内容请放进 subpage 指向的文件",
        ));
    }
    if subpage.is_none() && object.get("children").is_none() {
        return Err(LayoutError::new(
            "scrollable_page 缺 children 或 subpage；页面内容必须放在子页面文件里",
        ));
    }
    Ok(Node::ScrollablePage {
        name,
        padding,
        gap,
        client_gap,
        scrollbar,
        visible,
        subpage,
        children,
    })
}

fn parse_combo_box(object: &serde_json::Map<String, Value>) -> Result<Node, LayoutError> {
    let name = required_name(object)?;
    let items = object
        .get("items")
        .and_then(Value::as_array)
        .ok_or_else(|| LayoutError::new("combo_box 缺 items 数组"))?;
    let mut parsed = Vec::with_capacity(items.len());
    for (index, item) in items.iter().enumerate() {
        let text = item
            .as_str()
            .ok_or_else(|| LayoutError::new(format!("combo_box.items[{index}] 必须是字符串")))?;
        parsed.push(text.to_owned());
    }
    let selected = optional_index(object, "selected")?;
    let placeholder = object
        .get("placeholder")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let width = optional_number(object, "width")?.unwrap_or(220.0);
    let editable = object
        .get("editable")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let max_list_height = optional_number(object, "max_list_height")?.unwrap_or(240.0);
    Ok(Node::ComboBox {
        name,
        items: parsed,
        selected,
        placeholder,
        width,
        editable,
        max_list_height,
    })
}

fn parse_calendar_box(object: &serde_json::Map<String, Value>) -> Result<Node, LayoutError> {
    let name = required_name(object)?;
    let selected = optional_date(object, "selected")?;
    let width = optional_number(object, "width")?.unwrap_or(220.0);
    let placeholder = object
        .get("placeholder")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let month_mode = object
        .get("month_mode")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    Ok(Node::CalendarBox {
        name,
        selected,
        width,
        placeholder,
        month_mode,
    })
}

fn parse_active_panel(object: &serde_json::Map<String, Value>) -> Result<Node, LayoutError> {
    let name = required_name(object)?;
    let src = object
        .get("src")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|src| !src.is_empty())
        .ok_or_else(|| LayoutError::new(format!("active_panel {name} 缺 src")))?
        .to_owned();
    let title = object
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let number = |field: &str, default: f32| -> Result<f32, LayoutError> {
        Ok(optional_number(object, field)?.unwrap_or(default))
    };
    let width = number("width", 360.0)?;
    let height = number("height", 260.0)?;
    if width <= 0.0 || height <= 0.0 {
        return Err(LayoutError::new(format!(
            "active_panel {name} 的宽高必须大于 0"
        )));
    }
    let min_width = number("min_width", 160.0)?;
    let min_height = number("min_height", 80.0)?;
    if min_width <= 0.0 || min_height <= 0.0 {
        return Err(LayoutError::new(format!(
            "active_panel {name} 的最小尺寸必须大于 0"
        )));
    }
    let max_width = optional_number(object, "max_width")?;
    let max_height = optional_number(object, "max_height")?;
    if let Some(max) = max_width
        && max < min_width
    {
        return Err(LayoutError::new(format!(
            "active_panel {name} 的 min_width 大于 max_width"
        )));
    }
    if let Some(max) = max_height
        && max < min_height
    {
        return Err(LayoutError::new(format!(
            "active_panel {name} 的 min_height 大于 max_height"
        )));
    }
    Ok(Node::ActivePanel(ActivePanelSpec {
        name,
        title,
        src,
        x: number("x", 24.0)?,
        y: number("y", 24.0)?,
        width,
        height,
        min_width,
        min_height,
        max_width,
        max_height,
        collapsed: object
            .get("collapsed")
            .and_then(Value::as_bool)
            .unwrap_or(false),
    }))
}

fn parse_table(object: &serde_json::Map<String, Value>) -> Result<Node, LayoutError> {
    let columns = match object.get("columns") {
        None => vec![GridTrack::Fraction(1.0)],
        Some(value) => {
            let columns = value
                .as_array()
                .ok_or_else(|| LayoutError::new("table.columns 必须是数组"))?;
            if columns.is_empty() {
                return Err(LayoutError::new("table.columns 不能为空"));
            }
            columns
                .iter()
                .enumerate()
                .map(|(index, value)| parse_track(value, &format!("table.columns[{index}]")))
                .collect::<Result<Vec<_>, _>>()?
        }
    };
    let header = match object.get("header") {
        Some(value) => parse_table_cells(value, "table.header")?,
        None => Vec::new(),
    };
    let rows = object
        .get("rows")
        .and_then(Value::as_array)
        .ok_or_else(|| LayoutError::new("table 缺 rows 数组"))?;
    let mut parsed_rows = Vec::with_capacity(rows.len());
    for (index, row) in rows.iter().enumerate() {
        parsed_rows.push(parse_table_cells(row, &format!("table.rows[{index}]"))?);
    }
    Ok(Node::Table(TableSpec {
        columns,
        header,
        rows: parsed_rows,
        row_gap: optional_number(object, "row_gap")?,
        padding: optional_number(object, "padding")?,
        cell_padding: optional_number(object, "cell_padding")?,
        header_background: object
            .get("header_background")
            .and_then(Value::as_bool)
            .unwrap_or(true),
        separator: object
            .get("separator")
            .and_then(Value::as_bool)
            .unwrap_or(true),
        full_width: object
            .get("full_width")
            .and_then(Value::as_bool)
            .unwrap_or(true),
    }))
}

fn parse_table_cells(value: &Value, field: &str) -> Result<Vec<TableCellSpec>, LayoutError> {
    let cells = value
        .as_array()
        .ok_or_else(|| LayoutError::new(format!("{field} 必须是数组")))?;
    cells
        .iter()
        .enumerate()
        .map(|(index, cell)| parse_table_cell(cell, &format!("{field}[{index}]")))
        .collect()
}

fn parse_table_cell(value: &Value, field: &str) -> Result<TableCellSpec, LayoutError> {
    match value {
        Value::String(text) => Ok(TableCellSpec {
            text: text.clone(),
            style: None,
            span: 1,
        }),
        Value::Object(cell) => {
            allow_fields(cell, field, &["text", "style", "span"])?;
            let text = cell
                .get("text")
                .and_then(Value::as_str)
                .ok_or_else(|| LayoutError::new(format!("{field} 缺 text")))?;
            let span = match cell.get("span") {
                None => 1,
                Some(value) => value
                    .as_u64()
                    .filter(|span| *span > 0)
                    .ok_or_else(|| LayoutError::new(format!("{field}.span 必须是正整数")))?
                    as usize,
            };
            let style = if cell.get("style").is_some() {
                Some(parse_text_style(cell, field)?)
            } else {
                None
            };
            Ok(TableCellSpec {
                text: text.to_owned(),
                style,
                span,
            })
        }
        _ => Err(LayoutError::new(format!(
            "{field} 必须是字符串或 {{ text, style?, span? }} 对象"
        ))),
    }
}

fn parse_track(value: &Value, field: &str) -> Result<GridTrack, LayoutError> {
    if let Some(fixed) = value.as_f64() {
        let fixed = fixed as f32;
        if !fixed.is_finite() || fixed < 0.0 {
            return Err(LayoutError::new(format!("{field} 必须是正数")));
        }
        return Ok(GridTrack::Fixed(fixed));
    }
    let text = value
        .as_str()
        .map(str::trim)
        .ok_or_else(|| LayoutError::new(format!("{field} 必须是数字或列宽字符串")))?;
    if text.eq_ignore_ascii_case("auto") {
        return Ok(GridTrack::Auto);
    }
    if let Some(fraction) = text.strip_suffix("fr") {
        let fraction = fraction
            .trim()
            .parse::<f32>()
            .map_err(|_| LayoutError::new(format!("{field} 的 fr 值不是数字：{text}")))?;
        if !fraction.is_finite() || fraction < 0.0 {
            return Err(LayoutError::new(format!("{field} 的 fr 值必须是非负数")));
        }
        return Ok(GridTrack::Fraction(fraction));
    }
    if let Some(percent) = text.strip_suffix('%') {
        let percent = percent
            .trim()
            .parse::<f32>()
            .map_err(|_| LayoutError::new(format!("{field} 的百分比不是数字：{text}")))?;
        if !(0.0..=100.0).contains(&percent) {
            return Err(LayoutError::new(format!("{field} 的百分比必须在 0–100")));
        }
        return Ok(GridTrack::Percent(percent / 100.0));
    }
    let fixed = text
        .parse::<f32>()
        .map_err(|_| LayoutError::new(format!("{field} 不是合法列宽：{text}")))?;
    if !fixed.is_finite() || fixed < 0.0 {
        return Err(LayoutError::new(format!("{field} 必须是正数")));
    }
    Ok(GridTrack::Fixed(fixed))
}

fn optional_number(
    object: &serde_json::Map<String, Value>,
    field: &str,
) -> Result<Option<f32>, LayoutError> {
    object
        .get(field)
        .map(|value| number(value, field))
        .transpose()
}

fn optional_index(
    object: &serde_json::Map<String, Value>,
    field: &str,
) -> Result<Option<usize>, LayoutError> {
    let Some(value) = object.get(field) else {
        return Ok(None);
    };
    if value.is_null() {
        return Ok(None);
    }
    value
        .as_u64()
        .map(|index| index as usize)
        .map(Some)
        .ok_or_else(|| LayoutError::new(format!("{field} 必须是非负整数")))
}

fn optional_date(
    object: &serde_json::Map<String, Value>,
    field: &str,
) -> Result<Option<CalendarDate>, LayoutError> {
    let Some(value) = object.get(field) else {
        return Ok(None);
    };
    if value.is_null() {
        return Ok(None);
    }
    let text = value
        .as_str()
        .ok_or_else(|| LayoutError::new(format!("{field} 必须是 yyyy-MM-dd 字符串")))?;
    CalendarDate::from_iso(text)
        .map(Some)
        .ok_or_else(|| LayoutError::new(format!("{field} 不是合法日期：{text}")))
}

fn parse_bool_spec(value: &Value, field: &str) -> Result<BoolSpec, LayoutError> {
    match value {
        Value::Bool(value) => Ok(BoolSpec::Fixed(*value)),
        Value::String(text) => {
            if let Some(path) = binding_path(text) {
                Ok(BoolSpec::Binding(path.to_owned()))
            } else if text.eq_ignore_ascii_case("true") {
                Ok(BoolSpec::Fixed(true))
            } else if text.eq_ignore_ascii_case("false") {
                Ok(BoolSpec::Fixed(false))
            } else {
                Err(LayoutError::new(format!(
                    "{field} 必须是 bool 或 {{{{path}}}} 绑定"
                )))
            }
        }
        _ => Err(LayoutError::new(format!(
            "{field} 必须是 bool 或 {{{{path}}}} 绑定"
        ))),
    }
}

fn parse_number_spec(value: &Value, field: &str) -> Result<NumberSpec, LayoutError> {
    if let Some(number) = value.as_f64() {
        return Ok(NumberSpec::Fixed(number as f32));
    }
    if let Some(text) = value.as_str() {
        if let Some(path) = binding_path(text) {
            return Ok(NumberSpec::Binding(path.to_owned()));
        }
        if let Ok(number) = text.parse::<f32>() {
            return Ok(NumberSpec::Fixed(number));
        }
    }
    Err(LayoutError::new(format!(
        "{field} 必须是数字或 {{{{path}}}} 绑定"
    )))
}

fn binding_path(text: &str) -> Option<&str> {
    let text = text.trim();
    let path = text.strip_prefix("{{")?.strip_suffix("}}")?.trim();
    (!path.is_empty()).then_some(path)
}

fn bool_spec_or(
    object: &serde_json::Map<String, Value>,
    field: &str,
    default: bool,
) -> Result<BoolSpec, LayoutError> {
    object
        .get(field)
        .map(|value| parse_bool_spec(value, field))
        .transpose()
        .map(|value| value.unwrap_or(BoolSpec::Fixed(default)))
}

fn parse_radio_button(object: &serde_json::Map<String, Value>) -> Result<Node, LayoutError> {
    let name = required_name(object)?;
    let group = object
        .get("group")
        .and_then(Value::as_str)
        .filter(|group| !group.is_empty())
        .unwrap_or(&name)
        .to_owned();
    let index = object.get("index").and_then(Value::as_u64).unwrap_or(0);
    let value = bool_spec_or(object, "value", false)?;
    let enabled = object
        .get("enabled")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    Ok(Node::RadioButton {
        name,
        group,
        index,
        value,
        enabled,
    })
}

fn parse_check_box(object: &serde_json::Map<String, Value>) -> Result<Node, LayoutError> {
    let name = required_name(object)?;
    let value = bool_spec_or(object, "value", false)?;
    let enabled = object
        .get("enabled")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    Ok(Node::CheckBox {
        name,
        value,
        enabled,
    })
}

fn parse_switch(object: &serde_json::Map<String, Value>) -> Result<Node, LayoutError> {
    let name = required_name(object)?;
    let value = bool_spec_or(object, "value", false)?;
    let enabled = object
        .get("enabled")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    Ok(Node::Switch {
        name,
        value,
        enabled,
    })
}

fn parse_slide_rail(object: &serde_json::Map<String, Value>) -> Result<Node, LayoutError> {
    let name = required_name(object)?;
    let width = optional_number(object, "width")?.unwrap_or(160.0);
    let minimum = object.get("minimum").and_then(Value::as_i64).unwrap_or(0);
    let maximum = object.get("maximum").and_then(Value::as_i64).unwrap_or(100);
    let value = object
        .get("value")
        .map(|value| parse_number_spec(value, "numeric_slide_rail.value"))
        .transpose()?
        .unwrap_or(NumberSpec::Fixed(minimum as f32));
    let enabled = object
        .get("enabled")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    Ok(Node::NumericSlideRail {
        name,
        width,
        minimum,
        maximum,
        value,
        enabled,
    })
}

fn parse_hint_font(value: &Value) -> Result<crate::hint_box::HintFont, LayoutError> {
    let object = value
        .as_object()
        .ok_or_else(|| LayoutError::new("hint_text_font 必须是对象 { name, size, style }"))?;
    allow_fields(
        object,
        "hint_text_font",
        &["name", "family", "size", "style"],
    )?;
    let name = object
        .get("name")
        .or_else(|| object.get("family"))
        .map(|value| {
            value
                .as_str()
                .ok_or_else(|| LayoutError::new("hint_text_font.name 必须是字符串"))
        })
        .transpose()?
        .filter(|name| !name.trim().is_empty())
        .map(str::to_owned);
    let size = object
        .get("size")
        .map(|value| number(value, "hint_text_font.size"))
        .transpose()?
        .unwrap_or(13.0);
    if size <= 0.0 {
        return Err(LayoutError::new("hint_text_font.size 必须是正数"));
    }
    let style = match object.get("style") {
        None => crate::hint_box::HintFontStyle::Normal,
        Some(value) => {
            let text = value
                .as_str()
                .ok_or_else(|| LayoutError::new("hint_text_font.style 必须是字符串"))?;
            crate::hint_box::HintFontStyle::parse(text).ok_or_else(|| {
                LayoutError::new("hint_text_font.style 只能是 normal / bold / italic / bold_italic")
            })?
        }
    };
    Ok(crate::hint_box::HintFont { name, size, style })
}

fn parse_hint_box(object: &serde_json::Map<String, Value>) -> Result<Node, LayoutError> {
    let name = required_name(object)?;
    let hint_text = object
        .get("hint_text")
        .or_else(|| object.get("text"))
        .and_then(Value::as_str)
        .ok_or_else(|| LayoutError::new("hint_box 缺 hint_text"))?
        .to_owned();
    let text_font = object
        .get("hint_text_font")
        .map(parse_hint_font)
        .transpose()?;
    Ok(Node::HintBox {
        name,
        hint_text,
        text_color: color_attr(object, "hint_text_color")?,
        text_font,
        shape_color: color_attr(object, "shape_color")?,
    })
}

fn parse_button_slide_rail(object: &serde_json::Map<String, Value>) -> Result<Node, LayoutError> {
    let name = required_name(object)?;
    let list = object
        .get("list")
        .and_then(Value::as_array)
        .ok_or_else(|| LayoutError::new("button_slide_rail 缺 list 数组"))?;
    if list.is_empty() {
        return Err(LayoutError::new("button_slide_rail.list 不能为空"));
    }
    let mut items = Vec::with_capacity(list.len());
    for (index, value) in list.iter().enumerate() {
        let text = value.as_str().ok_or_else(|| {
            LayoutError::new(format!("button_slide_rail.list[{index}] 必须是字符串"))
        })?;
        items.push(text.to_owned());
    }
    let selected = optional_index(object, "selected")?.unwrap_or(0);
    Ok(Node::ButtonSlideRail {
        name,
        list: items,
        selected,
        border_color: color_attr(object, "border_color")?,
        back_color: color_attr(object, "back_color")?,
        slider_color: color_attr(object, "slider_color")?,
        selected_item_color: color_attr(object, "selected_item_color")?,
        normal_item_color: color_attr(object, "normal_item_color")?,
    })
}

fn parse_drop_down_button(object: &serde_json::Map<String, Value>) -> Result<Node, LayoutError> {
    let name = required_name(object)?;
    let text = object
        .get("text")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let width = optional_number(object, "width")?.unwrap_or(180.0);
    let editable = object
        .get("editable")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let expanded = bool_spec_or(object, "expanded", false)?;
    Ok(Node::DropDownButton {
        name,
        text,
        width,
        editable,
        expanded,
    })
}

fn parse_stack(object: &serde_json::Map<String, Value>) -> Result<Node, LayoutError> {
    let layout = parse_stack_layout(object)?;
    let children = parse_children(object)?;
    Ok(Node::Stack { layout, children })
}

/// `layout` 对象允许的字段；具体类型再各自校验。
const LAYOUT_FIELDS: &[&str] = &[
    "type",
    "direction",
    "wrap",
    "justify",
    "align",
    "gap",
    "padding",
    "columns",
    "rows",
    "row_gap",
    "column_gap",
    "min_item_width",
    "breakpoints",
];

fn parse_stack_layout(object: &serde_json::Map<String, Value>) -> Result<StackLayout, LayoutError> {
    let layout = match object.get("layout") {
        None => None,
        Some(Value::Object(layout)) => Some(layout),
        Some(_) => return Err(LayoutError::new("layout 必须是对象")),
    };
    if let Some(layout) = layout {
        allow_fields(layout, "layout", LAYOUT_FIELDS)?;
    }
    let kind = match layout
        .and_then(|layout| layout.get("type"))
        .and_then(Value::as_str)
    {
        None | Some("flex") => StackKind::Flex,
        Some("responsive") => StackKind::Responsive,
        Some("grid") => StackKind::Grid,
        Some(other) => {
            return Err(LayoutError::new(format!(
                "layout.type 只支持 flex / responsive / grid，读到 {other}"
            )));
        }
    };
    if let Some(layout) = layout {
        let invalid: &[&str] = match kind {
            StackKind::Flex => &["columns", "rows", "row_gap", "column_gap", "min_item_width"],
            StackKind::Responsive => &[
                "direction",
                "wrap",
                "columns",
                "rows",
                "row_gap",
                "column_gap",
            ],
            StackKind::Grid => &["direction", "wrap", "justify", "align", "min_item_width"],
        };
        for field in invalid {
            if layout.contains_key(*field) {
                return Err(LayoutError::new(format!(
                    "layout.{field} 不能用于 {} 布局",
                    match kind {
                        StackKind::Flex => "flex",
                        StackKind::Responsive => "responsive",
                        StackKind::Grid => "grid",
                    }
                )));
            }
        }
    }
    let direction = match kind {
        StackKind::Responsive => Direction::Row,
        _ => parse_direction(layout)?,
    };
    let wrap = match kind {
        StackKind::Responsive => true,
        _ => layout
            .and_then(|layout| layout.get("wrap"))
            .and_then(Value::as_bool)
            .unwrap_or(false),
    };
    let justify = parse_justify(layout)?;
    let align = parse_align(layout)?.unwrap_or(match direction {
        Direction::Row => Align::Center,
        Direction::Column => Align::Start,
    });
    let gap = parse_gap(layout, "layout.gap")?;
    let padding = parse_padding(object, layout)?;
    let columns = parse_columns(layout, kind)?;
    let rows = parse_rows(layout)?;
    let row_gap = layout
        .map(|layout| optional_number(layout, "row_gap"))
        .transpose()?
        .flatten();
    let column_gap = layout
        .map(|layout| optional_number(layout, "column_gap"))
        .transpose()?
        .flatten();
    let min_item_width = layout
        .map(|layout| optional_number(layout, "min_item_width"))
        .transpose()?
        .flatten();
    if let Some(width) = min_item_width
        && width < 0.0
    {
        return Err(LayoutError::new("layout.min_item_width 不能为负数"));
    }
    let breakpoints = parse_breakpoints(layout, kind)?;
    Ok(StackLayout {
        kind,
        direction,
        wrap,
        justify,
        align,
        gap,
        padding,
        columns,
        rows,
        row_gap,
        column_gap,
        min_item_width,
        breakpoints,
    })
}

fn parse_direction(
    layout: Option<&serde_json::Map<String, Value>>,
) -> Result<Direction, LayoutError> {
    match layout
        .and_then(|layout| layout.get("direction"))
        .and_then(Value::as_str)
    {
        None | Some("column") => Ok(Direction::Column),
        Some("row") => Ok(Direction::Row),
        Some(other) => Err(LayoutError::new(format!(
            "layout.direction 只支持 row / column，读到 {other}"
        ))),
    }
}

fn parse_justify(layout: Option<&serde_json::Map<String, Value>>) -> Result<Justify, LayoutError> {
    match layout
        .and_then(|layout| layout.get("justify"))
        .and_then(Value::as_str)
    {
        None | Some("start") => Ok(Justify::Start),
        Some("center") => Ok(Justify::Center),
        Some("end") => Ok(Justify::End),
        Some("space-between") => Ok(Justify::SpaceBetween),
        Some("space-around") => Ok(Justify::SpaceAround),
        Some("space-evenly") => Ok(Justify::SpaceEvenly),
        Some(other) => Err(LayoutError::new(format!(
            "layout.justify 只支持 start / center / end / space-between / space-around / space-evenly，读到 {other}"
        ))),
    }
}

fn parse_align(
    layout: Option<&serde_json::Map<String, Value>>,
) -> Result<Option<Align>, LayoutError> {
    match layout
        .and_then(|layout| layout.get("align"))
        .and_then(Value::as_str)
    {
        None => Ok(None),
        Some("start") => Ok(Some(Align::Start)),
        Some("center") => Ok(Some(Align::Center)),
        Some("end") => Ok(Some(Align::End)),
        Some("stretch") => Ok(Some(Align::Stretch)),
        Some(other) => Err(LayoutError::new(format!(
            "layout.align 只支持 start / center / end / stretch，读到 {other}"
        ))),
    }
}

fn parse_gap(
    layout: Option<&serde_json::Map<String, Value>>,
    field: &str,
) -> Result<f32, LayoutError> {
    Ok(layout
        .and_then(|layout| layout.get("gap"))
        .map(|value| number(value, field))
        .transpose()?
        .unwrap_or(0.0)
        .max(0.0))
}

fn parse_columns(
    layout: Option<&serde_json::Map<String, Value>>,
    kind: StackKind,
) -> Result<Vec<GridTrack>, LayoutError> {
    let Some(layout) = layout else {
        return Ok(if kind == StackKind::Grid {
            vec![GridTrack::Fraction(1.0)]
        } else {
            Vec::new()
        });
    };
    match layout.get("columns") {
        None => Ok(if kind == StackKind::Grid {
            vec![GridTrack::Fraction(1.0)]
        } else {
            Vec::new()
        }),
        Some(Value::Array(columns)) => columns
            .iter()
            .enumerate()
            .map(|(index, value)| parse_track(value, &format!("layout.columns[{index}]")))
            .collect(),
        Some(value) => {
            let count = number(value, "layout.columns")?;
            if !count.is_finite() || count < 0.0 || count.fract() != 0.0 {
                return Err(LayoutError::new("layout.columns 必须是正整数或轨道数组"));
            }
            let count = count as usize;
            if count == 0 {
                return Err(LayoutError::new("layout.columns 不能为 0"));
            }
            Ok(vec![GridTrack::Fraction(1.0); count])
        }
    }
}

fn parse_rows(
    layout: Option<&serde_json::Map<String, Value>>,
) -> Result<Vec<GridTrack>, LayoutError> {
    let Some(layout) = layout else {
        return Ok(Vec::new());
    };
    let Some(rows) = layout.get("rows") else {
        return Ok(Vec::new());
    };
    let rows = rows
        .as_array()
        .ok_or_else(|| LayoutError::new("layout.rows 必须是轨道数组"))?;
    rows.iter()
        .enumerate()
        .map(|(index, value)| parse_track(value, &format!("layout.rows[{index}]")))
        .collect()
}

fn parse_breakpoints(
    layout: Option<&serde_json::Map<String, Value>>,
    kind: StackKind,
) -> Result<Vec<Breakpoint>, LayoutError> {
    let Some(layout) = layout else {
        return Ok(Vec::new());
    };
    let Some(breakpoints) = layout.get("breakpoints") else {
        return Ok(Vec::new());
    };
    let breakpoints = breakpoints
        .as_array()
        .ok_or_else(|| LayoutError::new("layout.breakpoints 必须是数组"))?;
    let mut parsed = Vec::with_capacity(breakpoints.len());
    for (index, value) in breakpoints.iter().enumerate() {
        let field = format!("layout.breakpoints[{index}]");
        let object = value
            .as_object()
            .ok_or_else(|| LayoutError::new(format!("{field} 必须是对象")))?;
        allow_fields(
            object,
            &field,
            &[
                "max_width",
                "direction",
                "wrap",
                "justify",
                "align",
                "gap",
                "padding",
                "columns",
                "rows",
                "row_gap",
                "column_gap",
                "min_item_width",
            ],
        )?;
        let max_width = object
            .get("max_width")
            .map(|value| number(value, &format!("{field}.max_width")))
            .transpose()?
            .ok_or_else(|| LayoutError::new(format!("{field}.max_width 是必填字段")))?;
        if max_width <= 0.0 {
            return Err(LayoutError::new(format!("{field}.max_width 必须是正数")));
        }
        let has = |field: &str| object.contains_key(field);
        match kind {
            StackKind::Grid
                if has("direction") || has("wrap") || has("justify") || has("align") =>
            {
                return Err(LayoutError::new(format!(
                    "{field} 在 grid 布局里不能覆盖 direction / wrap / justify / align"
                )));
            }
            StackKind::Flex if has("columns") || has("rows") || has("min_item_width") => {
                return Err(LayoutError::new(format!(
                    "{field} 在 flex 布局里不能覆盖 columns / rows / min_item_width"
                )));
            }
            StackKind::Responsive
                if has("direction") || has("wrap") || has("columns") || has("rows") =>
            {
                return Err(LayoutError::new(format!(
                    "{field} 在 responsive 布局里不能覆盖 direction / wrap / columns / rows"
                )));
            }
            _ => {}
        }
        let direction = if has("direction") {
            Some(parse_direction(Some(object))?)
        } else {
            None
        };
        let wrap =
            match object.get("wrap") {
                None => None,
                Some(value) => Some(value.as_bool().ok_or_else(|| {
                    LayoutError::new(format!("{field}.wrap 必须是 true / false"))
                })?),
            };
        let justify = if has("justify") {
            Some(parse_justify(Some(object))?)
        } else {
            None
        };
        let align = if has("align") {
            parse_align(Some(object))?
        } else {
            None
        };
        let gap = object
            .get("gap")
            .map(|value| number(value, &format!("{field}.gap")))
            .transpose()?;
        let padding = object
            .get("padding")
            .map(|value| number(value, &format!("{field}.padding")))
            .transpose()?;
        let columns = if has("columns") {
            Some(parse_columns(Some(object), kind)?)
        } else {
            None
        };
        let rows = if has("rows") {
            Some(parse_rows(Some(object))?)
        } else {
            None
        };
        let row_gap = optional_number(object, "row_gap")?;
        let column_gap = optional_number(object, "column_gap")?;
        let min_item_width = optional_number(object, "min_item_width")?;
        if let Some(width) = min_item_width
            && width < 0.0
        {
            return Err(LayoutError::new(format!(
                "{field}.min_item_width 不能为负数"
            )));
        }
        parsed.push(Breakpoint {
            max_width,
            direction,
            wrap,
            justify,
            align,
            gap,
            padding,
            columns,
            rows,
            row_gap,
            column_gap,
            min_item_width,
        });
    }
    parsed.sort_by(|a, b| b.max_width.total_cmp(&a.max_width));
    Ok(parsed)
}

fn parse_panel(object: &serde_json::Map<String, Value>) -> Result<Node, LayoutError> {
    let padding = object
        .get("padding")
        .map(|value| number(value, "padding"))
        .transpose()?;
    let children = parse_children(object)?;
    Ok(Node::Panel { padding, children })
}

fn parse_padding(
    object: &serde_json::Map<String, Value>,
    layout: Option<&serde_json::Map<String, Value>>,
) -> Result<Edges, LayoutError> {
    let padding = object
        .get("padding")
        .or_else(|| layout.and_then(|layout| layout.get("padding")))
        .map(|value| number(value, "padding"))
        .transpose()?
        .unwrap_or(0.0)
        .max(0.0);
    Ok(Edges::all(padding))
}

fn parse_children(object: &serde_json::Map<String, Value>) -> Result<Vec<ParsedNode>, LayoutError> {
    let children = object
        .get("children")
        .and_then(Value::as_array)
        .ok_or_else(|| LayoutError::new("节点缺 children 数组"))?;
    children.iter().map(parse_node).collect()
}

/// 所有流式节点都允许的尺寸 / flex 字段。
const COMMON_NODE_FIELDS: &[&str] = &[
    "width",
    "height",
    "min_width",
    "max_width",
    "min_height",
    "max_height",
    "grow",
    "shrink",
    "align_self",
    "column",
    "row",
    "column_span",
    "row_span",
];

fn allow_node_fields(
    object: &serde_json::Map<String, Value>,
    node: &str,
    allowed: &[&str],
    allow_common: bool,
) -> Result<(), LayoutError> {
    for key in object.keys() {
        if allowed.contains(&key.as_str())
            || (allow_common && COMMON_NODE_FIELDS.contains(&key.as_str()))
        {
            continue;
        }
        return Err(LayoutError::new(format!(
            "{node} 不支持字段 {key}（支持：{}）",
            allowed.join(" / ")
        )));
    }
    Ok(())
}

fn parse_layout_attrs(object: &serde_json::Map<String, Value>) -> Result<LayoutAttrs, LayoutError> {
    let width = object
        .get("width")
        .map(|value| parse_dimension(value, "width"))
        .transpose()?;
    let height = object
        .get("height")
        .map(|value| parse_dimension(value, "height"))
        .transpose()?;
    let min_width = optional_non_negative(object, "min_width")?;
    let max_width = optional_non_negative(object, "max_width")?;
    let min_height = optional_non_negative(object, "min_height")?;
    let max_height = optional_non_negative(object, "max_height")?;
    if let (Some(min), Some(max)) = (min_width, max_width)
        && min > max
    {
        return Err(LayoutError::new("min_width 不能大于 max_width"));
    }
    if let (Some(min), Some(max)) = (min_height, max_height)
        && min > max
    {
        return Err(LayoutError::new("min_height 不能大于 max_height"));
    }
    let grow = optional_non_negative(object, "grow")?;
    let shrink = optional_non_negative(object, "shrink")?;
    let align_self = match object.get("align_self").and_then(Value::as_str) {
        None => None,
        Some("start") => Some(Align::Start),
        Some("center") => Some(Align::Center),
        Some("end") => Some(Align::End),
        Some("stretch") => Some(Align::Stretch),
        Some(other) => {
            return Err(LayoutError::new(format!(
                "align_self 只支持 start / center / end / stretch，读到 {other}"
            )));
        }
    };
    let grid_column = optional_index(object, "column")?;
    let grid_row = optional_index(object, "row")?;
    let column_span = optional_index(object, "column_span")?;
    let row_span = optional_index(object, "row_span")?;
    if let Some(span) = column_span
        && span == 0
    {
        return Err(LayoutError::new("column_span 必须大于 0"));
    }
    if let Some(span) = row_span
        && span == 0
    {
        return Err(LayoutError::new("row_span 必须大于 0"));
    }
    Ok(LayoutAttrs {
        width,
        height,
        min_width,
        max_width,
        min_height,
        max_height,
        grow,
        shrink,
        align_self,
        grid_column,
        grid_row,
        column_span,
        row_span,
    })
}

fn parse_dimension(value: &Value, field: &str) -> Result<Dimension, LayoutError> {
    if let Some(number) = value.as_f64().filter(|value| value.is_finite()) {
        return Ok(Dimension::Fixed((number as f32).max(0.0)));
    }
    let Some(text) = value.as_str() else {
        return Err(LayoutError::new(format!(
            "{field} 必须是数字、百分比、auto 或 {{{{path}}}}"
        )));
    };
    let text = text.trim();
    if text.eq_ignore_ascii_case("auto") {
        return Ok(Dimension::Auto);
    }
    if let Some(percent) = text.strip_suffix('%') {
        let percent = percent
            .trim()
            .parse::<f32>()
            .map_err(|_| LayoutError::new(format!("{field} 百分比格式不正确")))?;
        if !(0.0..=100.0).contains(&percent) {
            return Err(LayoutError::new(format!("{field} 百分比必须在 0–100 之间")));
        }
        return Ok(Dimension::Percent(percent / 100.0));
    }
    if let Some(path) = binding_path(text) {
        return Ok(Dimension::Binding(path.to_owned()));
    }
    text.parse::<f32>()
        .map(|value| Dimension::Fixed(value.max(0.0)))
        .map_err(|_| LayoutError::new(format!("{field} 必须是数字、百分比、auto 或 {{{{path}}}}")))
}

fn optional_non_negative(
    object: &serde_json::Map<String, Value>,
    field: &str,
) -> Result<Option<f32>, LayoutError> {
    let value = object
        .get(field)
        .map(|value| number(value, field))
        .transpose()?;
    if let Some(value) = value
        && value < 0.0
    {
        return Err(LayoutError::new(format!("{field} 不能为负数")));
    }
    Ok(value)
}

fn required_name(object: &serde_json::Map<String, Value>) -> Result<String, LayoutError> {
    object
        .get("name")
        .and_then(Value::as_str)
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| LayoutError::new("控件缺 name"))
}

fn number(value: &Value, field: &str) -> Result<f32, LayoutError> {
    value
        .as_f64()
        .map(|value| value as f32)
        .filter(|value| value.is_finite())
        .ok_or_else(|| LayoutError::new(format!("{field} 必须是数字")))
}

/// 可选布尔属性；缺省 `false`。
fn bool_attr(object: &serde_json::Map<String, Value>, key: &str) -> Result<bool, LayoutError> {
    bool_attr_or(object, key, false)
}

/// 必填布尔属性；缺失或类型不对都报错。
fn required_bool(
    object: &serde_json::Map<String, Value>,
    key: &str,
    field: &str,
) -> Result<bool, LayoutError> {
    let value = object
        .get(key)
        .ok_or_else(|| LayoutError::new(format!("{field} 是必填字段")))?;
    value
        .as_bool()
        .ok_or_else(|| LayoutError::new(format!("{field} 必须是 true / false")))
}

fn bool_attr_or(
    object: &serde_json::Map<String, Value>,
    key: &str,
    default: bool,
) -> Result<bool, LayoutError> {
    match object.get(key) {
        Some(value) => value
            .as_bool()
            .ok_or_else(|| LayoutError::new(format!("{key} 必须是 true / false"))),
        None => Ok(default),
    }
}

fn font_family_attr(
    object: &serde_json::Map<String, Value>,
) -> Result<Option<String>, LayoutError> {
    let Some(value) = object.get("font_family") else {
        return Ok(None);
    };
    let family = value
        .as_str()
        .ok_or_else(|| LayoutError::new("font_family 必须是字符串"))?;
    Ok((!family.trim().is_empty()).then(|| family.to_owned()))
}

/// 可选颜色属性：`#AARRGGBB` 或 `#RRGGBB`。
fn color_attr(
    object: &serde_json::Map<String, Value>,
    key: &str,
) -> Result<Option<Color>, LayoutError> {
    let Some(value) = object.get(key) else {
        return Ok(None);
    };
    let text = value
        .as_str()
        .ok_or_else(|| LayoutError::new(format!("{key} 必须是颜色字符串")))?;
    parse_color(text)
        .map(Some)
        .ok_or_else(|| LayoutError::new(format!("{key} 颜色写法不对：要 #AARRGGBB 或 #RRGGBB")))
}

/// 可选不透明度（0.0 - 1.0，缺省 1.0）。
fn opacity_attr(object: &serde_json::Map<String, Value>) -> Result<u8, LayoutError> {
    let Some(value) = object.get("opacity") else {
        return Ok(255);
    };
    let opacity = number(value, "opacity")?;
    Ok((opacity.clamp(0.0, 1.0) * 255.0).round() as u8)
}

/// 多行编辑框行间距（物理像素）；缺省 6。
fn line_spacing_attr(object: &serde_json::Map<String, Value>) -> Result<u16, LayoutError> {
    let Some(value) = object.get("line_spacing") else {
        return Ok(6);
    };
    let value = value
        .as_u64()
        .ok_or_else(|| LayoutError::new("line_spacing 必须是非负整数（物理像素）"))?;
    Ok(value.min(u16::MAX as u64) as u16)
}

fn max_length_attr(object: &serde_json::Map<String, Value>) -> Result<Option<usize>, LayoutError> {
    let Some(value) = object.get("max_length") else {
        return Ok(None);
    };
    let value = value
        .as_u64()
        .ok_or_else(|| LayoutError::new("max_length 必须是非负整数"))?;
    Ok((value > 0).then_some(value as usize))
}

fn text_type_attr(object: &serde_json::Map<String, Value>) -> Result<TextType, LayoutError> {
    let Some(value) = object.get("text_type") else {
        return Ok(TextType::PureText);
    };
    let index = value
        .as_u64()
        .and_then(|value| u8::try_from(value).ok())
        .and_then(TextType::from_index)
        .ok_or_else(|| LayoutError::new("text_type 必须是 0(纯文本)/1(数值)/2(密码)/3(富文本)"))?;
    Ok(index)
}

fn integer_range_attr(
    object: &serde_json::Map<String, Value>,
) -> Result<Option<(u32, u32)>, LayoutError> {
    let Some(value) = object.get("integer_range") else {
        return Ok(None);
    };
    let array = value
        .as_array()
        .filter(|array| array.len() == 2)
        .ok_or_else(|| LayoutError::new("integer_range 必须是 [min, max] 两个整数"))?;
    let min = array[0]
        .as_u64()
        .filter(|value| *value <= u64::from(u32::MAX))
        .ok_or_else(|| LayoutError::new("integer_range[0] 必须是非负整数"))? as u32;
    let max = array[1]
        .as_u64()
        .filter(|value| *value <= u64::from(u32::MAX))
        .ok_or_else(|| LayoutError::new("integer_range[1] 必须是非负整数"))? as u32;
    if min > max {
        return Err(LayoutError::new("integer_range 需要 min <= max"));
    }
    Ok(Some((min, max)))
}

/// 解析 `#AARRGGBB` / `#RRGGBB`（`#` 可省）。
fn parse_color(text: &str) -> Option<Color> {
    let hex = text.trim().trim_start_matches('#');
    let digits = u32::from_str_radix(hex, 16).ok()?;
    match hex.len() {
        8 => Some(Color::rgba(
            (digits >> 16) as u8,
            (digits >> 8) as u8,
            digits as u8,
            (digits >> 24) as u8,
        )),
        6 => Some(Color::rgb(
            (digits >> 16) as u8,
            (digits >> 8) as u8,
            digits as u8,
        )),
        _ => None,
    }
}

/// 把 `{{path.to.value}}` 换成数据里的值；缺失字段按空串处理并记警告。
fn resolve(text: &str, data: &Value) -> String {
    let mut output = String::new();
    let mut rest = text;
    while let Some(start) = rest.find("{{") {
        output.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let Some(end) = after.find("}}") else {
            output.push_str(&rest[start..]);
            return output;
        };
        let path = after[..end].trim();
        if let Some(value) = lookup(data, path) {
            output.push_str(&value);
        } else {
            tracing::warn!(path, "布局数据缺字段，按空串处理");
        }
        rest = &after[end + 2..];
    }
    output.push_str(rest);
    output
}

fn lookup_value<'a>(data: &'a Value, path: &str) -> Option<&'a Value> {
    let mut value = data;
    for part in path.split('.').filter(|part| !part.is_empty()) {
        value = match value {
            Value::Object(object) => object.get(part)?,
            Value::Array(array) => array.get(part.parse::<usize>().ok()?)?,
            _ => return None,
        };
    }
    Some(value)
}

fn lookup(data: &Value, path: &str) -> Option<String> {
    let value = lookup_value(data, path)?;
    Some(match value {
        Value::String(text) => text.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_minimal_layout() {
        let layout = AppLayout::parse(
            r##"{
                "version": 2,
                "window": {
                    "title": "T",
                    "size": [320, 200],
                    "show_close": true,
                    "show_maximize": true,
                    "show_minimize": true,
                    "allow_resize": true
                },
                "page": {
                    "layout": { "direction": "row", "gap": 8, "padding": 12 },
                    "children": [
                        { "type": "label", "text": "hi {{name}}" },
                        { "type": "text_button", "name": "go", "text": "Go" }
                    ]
                }
            }"##,
        )
        .expect("layout");
        let options = layout.window();
        assert_eq!(options.title, "T");
        assert_eq!(options.size, (320.0, 200.0));
        assert_eq!(options.caption_height, Some(36.0));
        assert!(options.show_close);
        assert!(options.show_maximize);
        assert!(options.show_minimize);
        assert!(options.allow_resize);
    }

    #[test]
    fn window_button_hover_colors_parse_and_reach_title_bar() {
        let mut layout = AppLayout::parse(
            r##"{
                "window": {
                    "title": "T",
                    "show_close": true,
                    "show_maximize": true,
                    "show_minimize": true,
                    "allow_resize": true,
                    "close_hover_back_color": "#112233",
                    "close_hover_fore_color": "#445566",
                    "minimize_hover_back_color": "#778899",
                    "minimize_hover_fore_color": "#aabbcc",
                    "maximize_hover_back_color": "#ddeeff",
                    "maximize_hover_fore_color": "#010203"
                },
                "page": { "children": [] }
            }"##,
        )
        .expect("窗口悬停色布局");
        assert_eq!(
            layout.window.close_hover_back_color,
            Some(Color::rgb(0x11, 0x22, 0x33))
        );
        assert_eq!(
            layout.window.close_hover_fore_color,
            Some(Color::rgb(0x44, 0x55, 0x66))
        );
        assert_eq!(
            layout.window.minimize_hover_back_color,
            Some(Color::rgb(0x77, 0x88, 0x99))
        );
        assert_eq!(
            layout.window.minimize_hover_fore_color,
            Some(Color::rgb(0xaa, 0xbb, 0xcc))
        );
        assert_eq!(
            layout.window.maximize_hover_back_color,
            Some(Color::rgb(0xdd, 0xee, 0xff))
        );
        assert_eq!(
            layout.window.maximize_hover_fore_color,
            Some(Color::rgb(0x01, 0x02, 0x03))
        );

        // 指针停在关闭按钮上时，AppLayout 把 JSON 颜色写进标题栏。
        let mut view = View::new(400.0, 200.0);
        view.pointer(375.0, 18.0);
        layout.build(&mut view, &Theme::dark(), &serde_json::json!({}), false);
        let document =
            view.build(|text, _slot, size| (text.chars().count() as f32 * size * 0.6, size * 1.25));
        assert!(document.elements.iter().any(|element| matches!(
            element,
            cloud_ui_render::Element::Rect { color, .. }
                if *color == Color::rgb(0x11, 0x22, 0x33)
        )));
        assert!(document.elements.iter().any(|element| matches!(
            element,
            cloud_ui_render::Element::Svg { source, .. } if source.contains("#445566")
        )));
    }

    #[test]
    fn window_button_hover_colors_default_to_theme() {
        let layout = AppLayout::parse(
            r#"{
                "window": {
                    "title": "T",
                    "show_close": true,
                    "show_maximize": true,
                    "show_minimize": true,
                    "allow_resize": true
                },
                "page": { "children": [] }
            }"#,
        )
        .expect("窗口缺省悬停色");
        assert!(layout.window.close_hover_back_color.is_none());
        assert!(layout.window.close_hover_fore_color.is_none());
        assert!(layout.window.minimize_hover_back_color.is_none());
        assert!(layout.window.minimize_hover_fore_color.is_none());
        assert!(layout.window.maximize_hover_back_color.is_none());
        assert!(layout.window.maximize_hover_fore_color.is_none());
    }

    #[test]
    fn window_minimum_size_parses_and_defaults_to_initial_size() {
        let layout = AppLayout::parse(
            r#"{
                "window": {
                    "size": [960, 680],
                    "show_close": true,
                    "show_maximize": true,
                    "show_minimize": true,
                    "allow_resize": true,
                    "minimum_width": 540,
                    "minimum_height": 580
                },
                "page": { "children": [] }
            }"#,
        )
        .expect("窗口最小尺寸布局");
        let options = layout.window();
        assert_eq!(options.minimum_width, Some(540.0));
        assert_eq!(options.minimum_height, Some(580.0));
        assert_eq!(options.minimum_size(), (540.0, 580.0));
        assert_eq!(options.initial_size(), (960.0, 680.0));

        let layout = AppLayout::parse(
            r#"{
                "window": {
                    "size": [960, 680],
                    "show_close": true,
                    "show_maximize": true,
                    "show_minimize": true,
                    "allow_resize": true,
                    "minimum_width": null,
                    "minimum_height": null
                },
                "page": { "children": [] }
            }"#,
        )
        .expect("窗口最小尺寸为空");
        let options = layout.window();
        assert_eq!(options.minimum_width, None);
        assert_eq!(options.minimum_height, None);
        assert_eq!(options.minimum_size(), (960.0, 680.0));
    }

    #[test]
    fn window_minimum_size_must_be_positive() {
        let error = AppLayout::parse(
            r#"{
                "window": {
                    "show_close": true,
                    "show_maximize": true,
                    "show_minimize": true,
                    "allow_resize": true,
                    "minimum_width": 0
                },
                "page": { "children": [] }
            }"#,
        )
        .expect_err("最小宽度为 0");
        assert!(error.to_string().contains("window.minimum_width"));
    }

    #[test]
    fn window_buttons_and_resize_can_be_disabled() {
        let layout = AppLayout::parse(
            r#"{
                "window": {
                    "title": "T",
                    "show_close": false,
                    "show_maximize": false,
                    "show_minimize": false,
                    "allow_resize": false
                },
                "page": { "children": [] }
            }"#,
        )
        .expect("layout");
        let options = layout.window();
        assert!(!options.show_close);
        assert!(!options.show_maximize);
        assert!(!options.show_minimize);
        assert!(!options.allow_resize);
    }

    #[test]
    fn window_buttons_are_required() {
        let error = AppLayout::parse(
            r#"{
                "window": {
                    "title": "T",
                    "show_close": true,
                    "show_maximize": true,
                    "show_minimize": true
                },
                "page": { "children": [] }
            }"#,
        )
        .expect_err("allow_resize 必填");
        assert!(error.to_string().contains("window.allow_resize"));

        let error = AppLayout::parse(
            r#"{
                "window": {
                    "title": "T",
                    "show_maximize": true,
                    "show_minimize": true,
                    "allow_resize": true
                },
                "page": { "children": [] }
            }"#,
        )
        .expect_err("show_close 必填");
        assert!(error.to_string().contains("window.show_close"));
    }

    #[test]
    fn layout_size_attrs_drive_percent_and_grow() {
        let mut layout = AppLayout::parse(
            r#"{
                "page": {
                    "scroll": false,
                    "layout": { "direction": "row", "gap": 10, "align": "stretch" },
                    "children": [
                        { "type": "panel", "width": "25%", "height": 50, "children": [] },
                        { "type": "panel", "width": "25%", "height": 50, "children": [] },
                        { "type": "panel", "grow": 1, "height": 50, "children": [] }
                    ]
                }
            }"#,
        )
        .expect("尺寸属性");
        let document = build_document(&mut layout, 400.0, 300.0);
        let mut rects = Vec::new();
        panel_rects(&document.elements, &mut rects, (400.0, 300.0));
        assert_eq!(rects.len(), 3, "应有三块面板");
        assert!((rects[0].2 - 100.0).abs() < 0.5, "25% 宽 = 100");
        assert!((rects[1].0 - 110.0).abs() < 0.5, "第二块 x = 100 + gap");
        assert!((rects[2].2 - 180.0).abs() < 0.5, "grow 吃掉剩余宽度");
    }

    #[test]
    fn layout_size_binding_resolves_to_points() {
        let mut layout = AppLayout::parse(
            r#"{
                "page": {
                    "scroll": false,
                    "children": [{
                        "type": "panel",
                        "width": "{{w}}",
                        "height": "{{h}}",
                        "children": []
                    }]
                }
            }"#,
        )
        .expect("尺寸绑定");
        let mut view = View::new(400.0, 300.0);
        let theme = Theme::dark();
        layout.build(
            &mut view,
            &theme,
            &serde_json::json!({ "w": 120, "h": 40 }),
            false,
        );
        let document =
            view.build(|text, _slot, size| (text.chars().count() as f32 * size * 0.6, size * 1.25));
        let mut rects = Vec::new();
        panel_rects(&document.elements, &mut rects, (400.0, 300.0));
        assert_eq!(rects.len(), 1);
        assert!((rects[0].2 - 120.0).abs() < 0.5);
        assert!((rects[0].3 - 40.0).abs() < 0.5);
    }

    #[test]
    fn breakpoints_switch_direction_by_window_width() {
        let mut layout = AppLayout::parse(
            r#"{
                "page": {
                    "scroll": false,
                    "layout": {
                        "direction": "column",
                        "gap": 10,
                        "breakpoints": [{ "max_width": 320, "direction": "row" }]
                    },
                    "children": [
                        { "type": "panel", "width": 50, "height": 40, "children": [] },
                        { "type": "panel", "width": 50, "height": 40, "children": [] }
                    ]
                }
            }"#,
        )
        .expect("断点布局");

        let wide = build_document(&mut layout, 500.0, 300.0);
        let mut wide_rects = Vec::new();
        panel_rects(&wide.elements, &mut wide_rects, (500.0, 300.0));
        assert!(
            (wide_rects[0].0 - wide_rects[1].0).abs() < 0.5,
            "宽窗口纵向"
        );
        assert!(wide_rects[1].1 > wide_rects[0].1);

        let narrow = build_document(&mut layout, 300.0, 300.0);
        let mut narrow_rects = Vec::new();
        panel_rects(&narrow.elements, &mut narrow_rects, (300.0, 300.0));
        assert!(
            (narrow_rects[0].1 - narrow_rects[1].1).abs() < 0.5,
            "窄窗口横向"
        );
        assert!(narrow_rects[1].0 > narrow_rects[0].0);
    }

    #[test]
    fn responsive_layout_wraps_at_min_item_width() {
        let mut layout = AppLayout::parse(
            r#"{
                "page": {
                    "scroll": false,
                    "layout": { "type": "responsive", "min_item_width": 150, "gap": 10 },
                    "children": [
                        { "type": "panel", "height": 40, "children": [] },
                        { "type": "panel", "height": 40, "children": [] },
                        { "type": "panel", "height": 40, "children": [] }
                    ]
                }
            }"#,
        )
        .expect("响应式布局");

        let wide = build_document(&mut layout, 600.0, 300.0);
        let mut wide_rects = Vec::new();
        panel_rects(&wide.elements, &mut wide_rects, (600.0, 300.0));
        assert!(
            (wide_rects[0].1 - wide_rects[2].1).abs() < 0.5,
            "宽窗口一行"
        );
        assert!((wide_rects[0].2 - 150.0).abs() < 0.5, "最小项宽生效");

        let narrow = build_document(&mut layout, 400.0, 300.0);
        let mut narrow_rects = Vec::new();
        panel_rects(&narrow.elements, &mut narrow_rects, (400.0, 300.0));
        assert!(narrow_rects[2].1 > narrow_rects[0].1, "窄窗口第三项换行");
    }

    #[test]
    fn grid_breakpoint_changes_column_count() {
        let mut layout = AppLayout::parse(
            r#"{
                "page": {
                    "scroll": false,
                    "layout": {
                        "type": "grid",
                        "columns": ["1fr", "1fr"],
                        "gap": 10,
                        "breakpoints": [{ "max_width": 300, "columns": ["1fr"] }]
                    },
                    "children": [
                        { "type": "panel", "height": 40, "children": [] },
                        { "type": "panel", "height": 40, "children": [] }
                    ]
                }
            }"#,
        )
        .expect("网格布局");

        let wide = build_document(&mut layout, 500.0, 300.0);
        let mut wide_rects = Vec::new();
        panel_rects(&wide.elements, &mut wide_rects, (500.0, 300.0));
        assert!(
            (wide_rects[0].1 - wide_rects[1].1).abs() < 0.5,
            "宽窗口两列"
        );
        assert!(wide_rects[1].0 > wide_rects[0].0);

        let narrow = build_document(&mut layout, 300.0, 300.0);
        let mut narrow_rects = Vec::new();
        panel_rects(&narrow.elements, &mut narrow_rects, (300.0, 300.0));
        assert!(narrow_rects[1].1 > narrow_rects[0].1, "窄窗口单列换行");
    }

    #[test]
    fn root_scrollbar_reserves_client_width() {
        let mut layout = AppLayout::parse(
            r#"{
                "page": {
                    "children": [{
                        "type": "panel",
                        "width": "100%",
                        "height": 600,
                        "children": []
                    }]
                }
            }"#,
        )
        .expect("根滚动宽度");
        let mut view = View::new(400.0, 200.0);
        let theme = Theme::dark();
        layout.build(&mut view, &theme, &serde_json::json!({}), false);
        let document =
            view.build(|text, _slot, size| (text.chars().count() as f32 * size * 0.6, size * 1.25));
        let metrics = view
            .scrollable_page_metrics("$page")
            .expect("根滚动 metrics");
        let client_right = metrics.rect.x + metrics.rect.width;
        assert!(
            (client_right - 392.0).abs() < 0.5,
            "客户区右边应停在滚动条左侧：{client_right}"
        );
        let mut rects = Vec::new();
        panel_rects(&document.elements, &mut rects, (400.0, 200.0));
        let panel = rects
            .iter()
            .find(|rect| rect.2 >= 100.0 && rect.3 >= 100.0)
            .expect("面板背景");
        assert!(
            panel.0 + panel.2 <= metrics.rect.x + metrics.rect.width + 0.5,
            "控件不能压到滚动条上"
        );
    }

    #[test]
    fn root_page_scrolls_when_content_overflows() {
        let mut layout = AppLayout::parse(
            r#"{
                "page": { "children": [{ "type": "spacer", "height": 600 }] }
            }"#,
        )
        .expect("根滚动");
        let document = build_document(&mut layout, 400.0, 200.0);
        assert!(
            document
                .scroll_targets
                .iter()
                .any(|target| target.name == "$page" && target.max > 0.0),
            "内容超高时应登记根滚动目标"
        );

        let mut layout = AppLayout::parse(
            r#"{
                "page": {
                    "scroll": false,
                    "children": [{ "type": "spacer", "height": 600 }]
                }
            }"#,
        )
        .expect("关闭根滚动");
        let document = build_document(&mut layout, 400.0, 200.0);
        assert!(
            !document
                .scroll_targets
                .iter()
                .any(|target| target.name == "$page"),
            "scroll: false 不应登记根滚动目标"
        );
    }

    #[test]
    fn root_scroll_places_following_siblings_after_tall_content() {
        let mut layout = AppLayout::parse(
            r#"{
                "page": {
                    "children": [
                        {
                            "type": "stem",
                            "layout": { "direction": "column" },
                            "children": [{ "type": "spacer", "height": 600 }]
                        },
                        { "type": "label", "text": "tail" }
                    ]
                }
            }"#,
        )
        .expect("根滚动布局");
        let document = build_document(&mut layout, 400.0, 200.0);
        let (_, y) = text_position(&document.elements, "tail").expect("tail 标签");
        assert!(y > 500.0, "尾部标签应排在超高内容之后，实际 y={y}");
    }

    #[test]
    fn button_slide_rail_json_parses_and_maps_regions() {
        let mut layout = AppLayout::parse(
            r#"{
                "page": {
                    "scroll": false,
                    "children": [{
                        "type": "button_slide_rail",
                        "name": "nav",
                        "list": ["甲", "乙", "丙"],
                        "selected": 1,
                        "width": "100%",
                        "height": 40
                    }]
                }
            }"#,
        )
        .expect("按钮滑轨布局");
        assert_eq!(layout.state.rails["nav"].selected, 1);
        assert_eq!(layout.button_slide_rail_selected_index("nav"), Some(1));
        assert_eq!(
            layout.button_slide_rail_selected_item("nav").as_deref(),
            Some("乙")
        );
        assert_eq!(
            rail_action("nav.button_slide_rail.2", &layout.state.rails),
            Some(("nav".to_owned(), 2))
        );
        let document = build_document(&mut layout, 400.0, 300.0);
        assert!(
            document
                .regions
                .iter()
                .any(|region| region.name == "nav.button_slide_rail.0")
        );
        assert!(
            document
                .regions
                .iter()
                .any(|region| region.name == "nav.button_slide_rail.2")
        );
    }

    #[test]
    fn button_slide_rail_wheel_steps_selection_and_clamps() {
        let mut layout = AppLayout::parse(
            r#"{
                "page": {
                    "scroll": false,
                    "children": [{
                        "type": "button_slide_rail",
                        "name": "nav",
                        "list": ["甲", "乙", "丙"],
                        "selected": 1
                    }]
                }
            }"#,
        )
        .expect("按钮滑轨布局");
        layout.wheel_button_slide_rail("nav", 1);
        assert_eq!(layout.button_slide_rail_selected_index("nav"), Some(2));
        assert!(matches!(
            layout.take_events().as_slice(),
            [LayoutEvent::ButtonSlideRailSelectedIndexChanged {
                name,
                selected_index,
            }] if name == "nav" && *selected_index == 2
        ));

        // 已经在最后一项：滚轮继续向下不改变、不派发事件。
        layout.wheel_button_slide_rail("nav", 1);
        assert_eq!(layout.button_slide_rail_selected_index("nav"), Some(2));
        assert!(layout.take_events().is_empty());

        layout.wheel_button_slide_rail("nav", -1);
        assert_eq!(layout.button_slide_rail_selected_index("nav"), Some(1));
        assert_eq!(
            layout.button_slide_rail_selected_item("nav").as_deref(),
            Some("乙")
        );
        assert_eq!(layout.take_events().len(), 1);

        // 第一项再向上同样夹住。
        layout.wheel_button_slide_rail("nav", -1);
        assert_eq!(layout.button_slide_rail_selected_index("nav"), Some(0));
        assert_eq!(layout.take_events().len(), 1);
        layout.wheel_button_slide_rail("nav", -1);
        assert_eq!(layout.button_slide_rail_selected_index("nav"), Some(0));
        assert!(layout.take_events().is_empty());
    }

    #[test]
    fn button_slide_rail_json_applies_color_attributes() {
        let mut layout = AppLayout::parse(
            r##"{
                "page": {
                    "scroll": false,
                    "children": [{
                        "type": "button_slide_rail",
                        "name": "nav",
                        "list": ["甲", "乙"],
                        "selected": 0,
                        "border_color": "#112233",
                        "back_color": "#445566",
                        "slider_color": "#778899",
                        "selected_item_color": "#aabbcc",
                        "normal_item_color": "#ddeeff"
                    }]
                }
            }"##,
        )
        .expect("按钮滑轨颜色布局");
        let document = build_document(&mut layout, 400.0, 200.0);
        let colors: Vec<Color> = document
            .elements
            .iter()
            .filter_map(|element| match element {
                cloud_ui_render::Element::Rect { color, .. } => Some(*color),
                _ => None,
            })
            .collect();
        for color in [
            Color::rgb(0x11, 0x22, 0x33),
            Color::rgb(0x44, 0x55, 0x66),
            Color::rgb(0x77, 0x88, 0x99),
        ] {
            assert!(colors.contains(&color), "缺少颜色 {color:?}");
        }
        let text_color = |needle: &str| {
            document
                .elements
                .iter()
                .find_map(|element| match element {
                    cloud_ui_render::Element::Text { text, color, .. } if text == needle => {
                        Some(*color)
                    }
                    _ => None,
                })
                .unwrap()
        };
        assert_eq!(text_color("甲"), Color::rgb(0xaa, 0xbb, 0xcc));
        assert_eq!(text_color("乙"), Color::rgb(0xdd, 0xee, 0xff));
    }

    #[test]
    fn button_slide_rail_slider_defaults_to_border_color() {
        let mut layout = AppLayout::parse(
            r##"{
                "page": {
                    "scroll": false,
                    "children": [{
                        "type": "button_slide_rail",
                        "name": "nav",
                        "list": ["甲", "乙"],
                        "border_color": "#112233"
                    }]
                }
            }"##,
        )
        .expect("按钮滑轨默认滑块颜色");
        let document = build_document(&mut layout, 400.0, 200.0);
        let border = Color::rgb(0x11, 0x22, 0x33);
        let count = document
            .elements
            .iter()
            .filter(|element| {
                matches!(element, cloud_ui_render::Element::Rect { color, .. } if *color == border)
            })
            .count();
        // 外框一次 + 滑块缺省跟随边框颜色一次。
        assert_eq!(count, 2);
    }

    #[test]
    fn resolves_nested_data() {
        let data = serde_json::json!({ "user": { "name": "Ada" }, "n": 3 });
        assert_eq!(resolve("{{ user.name }} / {{n}}", &data), "Ada / 3");
        assert_eq!(resolve("{{missing}}", &data), "");
        assert_eq!(resolve("plain", &data), "plain");
    }

    #[test]
    fn rejects_unknown_nodes() {
        let error = AppLayout::parse(
            r#"{
                "page": { "children": [{ "type": "chart" }] }
            }"#,
        )
        .expect_err("unknown node");
        assert!(error.to_string().contains("不支持的节点类型"));
    }

    #[test]
    fn parses_and_builds_composite_nodes() {
        let mut layout = AppLayout::parse(
            r##"{
                "version": 2,
                "page": {
                    "children": [
                        {
                            "type": "list_box",
                            "name": "recent",
                            "height": 80,
                            "selected": 0,
                            "items": [
                                "甲",
                                { "title": "乙", "detail": "说明", "action": "row-b" }
                            ]
                        },
                        {
                            "type": "scrollable_page",
                            "name": "page",
                            "height": 80,
                            "children": [{ "type": "label", "text": "页内" }]
                        },
                        {
                            "type": "combo_box",
                            "name": "combo",
                            "items": ["一", "二"],
                            "selected": 1,
                            "width": 160
                        },
                        {
                            "type": "calendar_box",
                            "name": "date",
                            "selected": "2026-11-15",
                            "width": 160
                        },
                        {
                            "type": "table",
                            "columns": [80, "1fr"],
                            "header": ["名称", "说明"],
                            "rows": [
                                ["甲", "第一行"],
                                [{ "text": "跨两列", "span": 2 }]
                            ]
                        },
                        { "type": "text_block", "text": "自动换行测试", "max_lines": 2 },
                        { "type": "text_edit", "name": "num", "text": "42", "text_type": 1 }
                    ]
                }
            }"##,
        )
        .expect("composite layout");

        assert_eq!(
            layout.state.lists["recent"].selected,
            Some(0),
            "JSON 的初始选中要进跨帧状态"
        );
        for action in ["recent#0", "row-b"] {
            assert!(
                layout.state.actions.contains_key(action),
                "列表行动作 {action} 应登记到动作表"
            );
        }

        let theme = Theme::dark();
        let data = serde_json::json!({});
        let mut view = View::new(400.0, 600.0);
        layout.build(&mut view, &theme, &data, false);
        let document =
            view.build(|text, _slot, size| (text.chars().count() as f32 * size * 0.6, size * 1.25));

        assert!(document.regions.iter().any(|region| region.name == "combo"));
        assert!(document.regions.iter().any(|region| region.name == "date"));
        assert!(any_element(&document.elements, &|element| matches!(
            element,
            cloud_ui_render::Element::ListBox(list) if list.region_name == "recent"
        )));
        let metrics = view
            .scrollable_page_metrics("page")
            .expect("可滚动页面应记录 metrics");
        assert!(metrics.viewport_height > 0.0);
        assert_eq!(layout.list_selected("recent"), Some(0));
        assert_eq!(layout.combo_selected("combo"), Some(1));
        assert_eq!(layout.combo_text("combo").as_deref(), Some("二"));
        assert_eq!(
            layout.calendar_selected("date"),
            CalendarDate::new(2026, 11, 15)
        );
        assert!(layout.set_combo_selected("combo", Some(0)));
        assert_eq!(layout.combo_selected("combo"), Some(0));
        assert!(layout.set_calendar_selected("date", CalendarDate::new(2026, 12, 1)));
        assert_eq!(
            layout.calendar_selected("date"),
            CalendarDate::new(2026, 12, 1)
        );
        assert!(!layout.set_combo_selected("missing", Some(0)));
        assert!(!layout.set_calendar_selected("missing", None));
    }

    #[test]
    fn parses_data_bound_controls_and_custom_nodes() {
        let mut layout = AppLayout::parse(
            r#"{
                "page": { "children": [
                    { "type": "flex_spacer" },
                    {
                        "type": "radio_button", "name": "r0", "group": "g", "index": 0,
                        "value": "{{r0}}"
                    },
                    { "type": "check_box", "name": "c0", "value": "{{c0}}" },
                    { "type": "switch", "name": "s0", "value": "{{s0}}" },
                    {
                        "type": "numeric_slide_rail", "name": "slide",
                        "width": 160, "minimum": 0, "maximum": 100,
                        "value": "{{slide_value}}"
                    },
                    {
                        "type": "drop_down_button", "name": "dd", "text": "{{dd_text}}",
                        "width": 180, "expanded": "{{dd_open}}"
                    },
                    { "type": "text_box", "name": "box", "height": 80, "auto_wrap": "{{wrap}}" },
                    { "type": "custom", "name": "canvas" }
                ] }
            }"#,
        )
        .expect("bound controls");
        layout.register_custom("canvas", |ui, theme, _data, _name| {
            ui.label("自定义画布", theme.label())
        });

        let theme = Theme::dark();
        let data = serde_json::json!({
            "r0": true, "c0": false, "s0": true, "slide_value": 42,
            "dd_text": "打开", "dd_open": false, "wrap": true
        });
        let mut view = View::new(400.0, 400.0);
        layout.build(&mut view, &theme, &data, false);
        let document =
            view.build(|text, _slot, size| (text.chars().count() as f32 * size * 0.6, size * 1.25));
        assert!(any_element(&document.elements, &|element| matches!(
            element,
            cloud_ui_render::Element::Text { text, .. } if text == "自定义画布"
        )));
    }

    #[test]
    fn validates_binding_paths_and_types() {
        let layout = AppLayout::parse(
            r#"{
                "page": { "children": [
                    { "type": "label", "text": "你好，{{user.name}}" },
                    { "type": "check_box", "name": "on", "value": "{{enabled}}" }
                ] }
            }"#,
        )
        .expect("binding layout");

        let errors = layout
            .validate_data(&serde_json::json!({}))
            .expect_err("缺失绑定应报错");
        assert_eq!(errors.len(), 2, "每个路径应各报一次");
        assert!(errors.iter().any(|error| error.path == "user.name"));
        assert!(errors.iter().any(|error| error.path == "enabled"));

        let errors = layout
            .validate_data(&serde_json::json!({
                "user": { "name": 3 },
                "enabled": "true"
            }))
            .expect_err("类型不匹配应报错");
        assert_eq!(errors.len(), 2);

        layout
            .validate_data(&serde_json::json!({
                "user": { "name": "Ada" },
                "enabled": true
            }))
            .expect("类型匹配");
    }

    #[test]
    fn rejects_unknown_fields_and_duplicate_stateful_names() {
        let error = AppLayout::parse(
            r#"{
                "page": { "children": [
                    { "type": "label", "text": "x", "colour": "red" }
                ] }
            }"#,
        )
        .expect_err("未知字段");
        assert!(error.to_string().contains("不支持字段 colour"));

        let error = AppLayout::parse(
            r#"{
                "page": { "children": [
                    { "type": "list_box", "name": "same", "items": [] },
                    { "type": "list_box", "name": "same", "items": [] }
                ] }
            }"#,
        )
        .expect_err("重名");
        assert!(error.to_string().contains("控件名 same 重复"));

        let error = AppLayout::parse(
            r#"{
                "page": { "children": [
                    { "type": "radio_button", "name": "a", "group": "g", "index": 0 },
                    { "type": "radio_button", "name": "b", "group": "g", "index": 0 }
                ] }
            }"#,
        )
        .expect_err("单选按钮组重复");
        assert!(error.to_string().contains("group `g` / index 0 重复"));
    }

    #[test]
    fn list_selection_can_be_set() {
        let mut layout = AppLayout::parse(
            r#"{
                "page": { "children": [
                    { "type": "list_box", "name": "recent", "selected": 0,
                      "items": ["甲", "乙"] }
                ] }
            }"#,
        )
        .expect("list layout");
        assert_eq!(layout.list_selected("recent"), Some(0));
        assert!(layout.set_list_selected("recent", Some(1)));
        assert_eq!(layout.list_selected("recent"), Some(1));
        assert!(!layout.set_list_selected("missing", Some(0)));
    }

    #[test]
    fn calendar_month_mode_defaults_false_and_can_be_set_in_json() {
        let layout = AppLayout::parse(
            r#"{
                "page": { "children": [
                    { "type": "calendar_box", "name": "plain" },
                    { "type": "calendar_box", "name": "months", "month_mode": true }
                ] }
            }"#,
        )
        .expect("calendar layout");
        let Node::Stack { children, .. } = &layout.page.node else {
            panic!("根应是 stack");
        };
        let Node::CalendarBox {
            month_mode: plain, ..
        } = &children[0].node
        else {
            panic!("第一个节点应是 calendar_box");
        };
        let Node::CalendarBox {
            month_mode: months, ..
        } = &children[1].node
        else {
            panic!("第二个节点应是 calendar_box");
        };
        assert!(!plain);
        assert!(months);
    }

    #[test]
    fn calendar_today_is_read_only() {
        let error = AppLayout::parse(
            r#"{
                "page": { "children": [{
                    "type": "calendar_box",
                    "name": "date",
                    "today": "2026-11-30"
                }] }
            }"#,
        )
        .expect_err("today 不允许配置");
        assert!(error.to_string().contains("today"), "{error}");
    }

    #[test]
    fn parses_table_column_tracks() {
        let layout = AppLayout::parse(
            r#"{
                "page": { "children": [{
                    "type": "table",
                    "columns": [100, "1fr", "50%", "auto"],
                    "rows": []
                }] }
            }"#,
        )
        .expect("table layout");
        let Node::Stack { children, .. } = &layout.page.node else {
            panic!("根应是 stack");
        };
        let Node::Table(table) = &children[0].node else {
            panic!("第一个节点应是表格");
        };
        assert_eq!(
            table.columns,
            [
                GridTrack::Fixed(100.0),
                GridTrack::Fraction(1.0),
                GridTrack::Percent(0.5),
                GridTrack::Auto,
            ]
        );
    }

    #[test]
    fn rejects_bad_composite_fields() {
        let error = AppLayout::parse(
            r#"{
                "page": { "children": [{
                    "type": "calendar_box",
                    "name": "date",
                    "selected": "2026-13-01"
                }] }
            }"#,
        )
        .expect_err("bad date");
        assert!(error.to_string().contains("不是合法日期"));

        let error = AppLayout::parse(
            r#"{
                "page": { "children": [{
                    "type": "table",
                    "columns": ["12em"],
                    "rows": []
                }] }
            }"#,
        )
        .expect_err("bad track");
        assert!(error.to_string().contains("不是合法列宽"));
    }

    const PANEL_MAIN: &str = r##"{
        "version": 2,
        "window": {
            "title": "主窗口",
            "size": [640, 480],
            "show_close": true,
            "show_maximize": true,
            "show_minimize": true,
            "allow_resize": true
        },
        "page": {
            "layout": { "direction": "column", "gap": 8 },
            "children": [
                { "type": "text_button", "name": "outer", "text": "外层" },
                {
                    "type": "active_panel",
                    "name": "settings",
                    "src": "settings.json",
                    "x": 40,
                    "y": 60,
                    "width": 320,
                    "height": 240,
                    "min_width": 160,
                    "min_height": 80,
                    "max_width": 400,
                    "max_height": 300
                }
            ]
        }
    }"##;

    const PANEL_SUB: &str = r##"{
        "version": 2,
        "window": {
            "title": "设置",
            "show_close": true,
            "show_maximize": true,
            "show_minimize": true,
            "allow_resize": true
        },
        "page": {
            "layout": { "direction": "column", "gap": 6 },
            "children": [
                { "type": "text_button", "name": "apply", "text": "应用" },
                {
                    "type": "list_box",
                    "name": "items",
                    "items": ["甲", "乙"],
                    "selected": 1
                },
                { "type": "label", "text": "{{sub.title}}" }
            ]
        }
    }"##;

    fn panel_layout() -> AppLayout {
        AppLayout::parse_with_sources(PANEL_MAIN, &[("settings.json", PANEL_SUB)])
            .expect("active_panel 布局")
    }

    fn panel_view(layout: &mut AppLayout, data: &Value) -> cloud_ui_render::Document {
        let mut view = View::new(640.0, 480.0);
        layout.build(&mut view, &Theme::light(), data, false);
        view.build(|text, _slot, size| (text.chars().count() as f32 * size * 0.6, size * 1.25))
    }

    fn any_element(
        elements: &[cloud_ui_render::Element],
        predicate: &dyn Fn(&cloud_ui_render::Element) -> bool,
    ) -> bool {
        elements.iter().any(|element| {
            predicate(element)
                || match element {
                    cloud_ui_render::Element::SelfDrawingPanel(panel) => {
                        any_element(&panel.children, predicate)
                            || any_element(&panel.draw, predicate)
                    }
                    _ => false,
                }
        })
    }

    fn panel_rects(
        elements: &[cloud_ui_render::Element],
        out: &mut Vec<(f32, f32, f32, f32)>,
        viewport: (f32, f32),
    ) {
        for element in elements {
            match element {
                cloud_ui_render::Element::Rect {
                    x,
                    y,
                    width,
                    height,
                    radius,
                    ..
                } if *radius > 0.0
                    && !(*width >= viewport.0 - 0.5 && *height >= viewport.1 - 0.5) =>
                {
                    out.push((*x, *y, *width, *height));
                }
                cloud_ui_render::Element::SelfDrawingPanel(panel) => {
                    panel_rects(&panel.children, out, viewport);
                    panel_rects(&panel.draw, out, viewport);
                }
                _ => {}
            }
        }
    }

    fn text_position(elements: &[cloud_ui_render::Element], needle: &str) -> Option<(f32, f32)> {
        for element in elements {
            match element {
                cloud_ui_render::Element::Text { x, y, text, .. } if text == needle => {
                    return Some((*x, *y));
                }
                cloud_ui_render::Element::SelfDrawingPanel(panel) => {
                    if let Some(position) = text_position(&panel.children, needle) {
                        return Some(position);
                    }
                    if let Some(position) = text_position(&panel.draw, needle) {
                        return Some(position);
                    }
                }
                _ => {}
            }
        }
        None
    }

    fn build_document(
        layout: &mut AppLayout,
        width: f32,
        height: f32,
    ) -> cloud_ui_render::Document {
        let mut view = View::new(width, height);
        let theme = Theme::dark();
        layout.build(&mut view, &theme, &serde_json::json!({}), false);
        view.build(|text, _slot, size| (text.chars().count() as f32 * size * 0.6, size * 1.25))
    }

    fn contains_text(elements: &[cloud_ui_render::Element], needle: &str) -> bool {
        elements.iter().any(|element| match element {
            cloud_ui_render::Element::Text { text, .. } => text == needle,
            cloud_ui_render::Element::SelfDrawingPanel(panel) => {
                contains_text(&panel.children, needle) || contains_text(&panel.draw, needle)
            }
            _ => false,
        })
    }

    fn has_panel_at(elements: &[cloud_ui_render::Element], rect: (f32, f32, f32, f32)) -> bool {
        elements.iter().any(|element| match element {
            cloud_ui_render::Element::SelfDrawingPanel(panel) => {
                (panel.x, panel.y, panel.width, panel.height) == rect
                    || has_panel_at(&panel.children, rect)
            }
            _ => false,
        })
    }

    #[test]
    fn active_panel_requires_a_source_root() {
        let error = AppLayout::parse(PANEL_MAIN).expect_err("parse 不能加载子页面");
        assert!(error.to_string().contains("AppLayout::load"), "{error}");
    }

    #[test]
    fn active_panel_loads_subpage_with_prefixed_names() {
        let mut layout = panel_layout();
        let panel = &layout.state.panels["settings"];
        assert_eq!(
            panel.fallback_title, "设置",
            "title 省略时退回子页面窗口标题"
        );
        assert_eq!(panel.rect, Rect::new(40.0, 60.0, 320.0, 240.0));
        assert_eq!(layout.active_panel_collapsed("settings"), Some(false));

        let sub = layout.subpage("settings").expect("子页面实例");
        assert_eq!(sub.prefix, "settings/");
        assert_eq!(
            sub.list_selected("items"),
            Some(1),
            "子页面 API 接受本地名字"
        );

        let data = serde_json::json!({ "sub": { "title": "子" } });
        layout
            .validate_data(&data)
            .expect("父布局应一并校验子页面绑定");
        let document = panel_view(&mut layout, &data);

        let names: Vec<&str> = document
            .regions
            .iter()
            .map(|region| region.name.as_str())
            .collect();
        let surface = names
            .iter()
            .position(|name| *name == "settings/__surface")
            .expect("面板表面要挡住下层控件");
        let apply = names
            .iter()
            .position(|name| *name == "settings/apply")
            .expect("子页面控件名要带前缀");
        assert!(surface < apply, "子页面控件应排在面板表面之后");
        assert!(names.contains(&"outer"), "普通页面内容照常构建");

        let Some(cloud_ui_render::Region { shape, .. }) = document
            .regions
            .iter()
            .find(|region| region.name == "settings/__surface")
        else {
            panic!("缺面板表面区域");
        };
        let cloud_ui_render::HitShape::Rect(rect) = shape else {
            panic!("面板表面应是矩形");
        };
        assert_eq!(
            (rect.x, rect.y, rect.width, rect.height),
            (40.0, 60.0, 320.0, 240.0),
            "表面应铺满面板"
        );
    }

    #[test]
    fn active_panel_validation_reaches_subpage_bindings() {
        let layout = panel_layout();
        let errors = layout
            .validate_data(&serde_json::json!({}))
            .expect_err("缺 sub.title");
        assert!(
            errors[0].location.contains("子页面 settings"),
            "{:?}",
            errors[0]
        );
    }

    #[test]
    fn active_panel_rejects_bad_contracts() {
        let error = AppLayout::parse_with_sources(
            r#"{
                "page": { "children": [{
                    "type": "active_panel",
                    "name": "p",
                    "src": "missing.json"
                }] }
            }"#,
            &[],
        )
        .expect_err("缺子页面");
        assert!(error.to_string().contains("missing.json"), "{error}");

        let error = AppLayout::parse_with_sources(
            r#"{
                "page": { "children": [{
                    "type": "active_panel",
                    "name": "p",
                    "src": "sub.json",
                    "min_width": 300,
                    "max_width": 200
                }] }
            }"#,
            &[("sub.json", r#"{ "page": { "children": [] } }"#)],
        )
        .expect_err("min > max");
        assert!(error.to_string().contains("min_width"), "{error}");

        let error = AppLayout::parse_with_sources(
            r#"{
                "page": { "children": [{
                    "type": "panel",
                    "children": [{
                        "type": "active_panel",
                        "name": "p",
                        "src": "sub.json"
                    }]
                }] }
            }"#,
            &[("sub.json", r#"{ "page": { "children": [] } }"#)],
        )
        .expect_err("不在页面根直接子节点");
        assert!(
            error.to_string().contains("直接放在页面根节点下"),
            "{error}"
        );

        let error = AppLayout::parse_with_sources(
            r#"{
                "page": { "children": [{
                    "type": "panel",
                    "children": [{
                        "type": "active_panel",
                        "name": "p",
                        "src": "sub.json"
                    }]
                }] }
            }"#,
            &[("sub.json", r#"{ "page": { "children": [] } }"#)],
        )
        .expect_err("不在页面根直接子节点");
        assert!(
            error.to_string().contains("直接放在页面根节点下"),
            "{error}"
        );
    }

    #[test]
    fn nested_active_panels_render_inside_the_parent_content() {
        let main = r##"{
            "page": { "children": [{
                "type": "active_panel",
                "name": "settings",
                "src": "settings.json",
                "x": 40,
                "y": 60,
                "width": 400,
                "height": 320
            }] }
        }"##;
        let settings = r##"{
            "page": { "layout": { "direction": "column", "padding": 10 }, "children": [
                { "type": "label", "text": "父页面" },
                {
                    "type": "active_panel",
                    "name": "inner",
                    "src": "inner.json",
                    "x": 20,
                    "y": 30,
                    "width": 220,
                    "height": 160
                }
            ] }
        }"##;
        let inner = r##"{
            "page": { "children": [
                { "type": "text_button", "name": "apply", "text": "内层" }
            ] }
        }"##;
        let mut layout = AppLayout::parse_with_sources(
            main,
            &[("settings.json", settings), ("inner.json", inner)],
        )
        .expect("嵌套面板");

        let sub = layout.subpage("settings").expect("子页面");
        assert_eq!(
            sub.active_panel_rect("inner"),
            Some((20.0, 30.0, 220.0, 160.0))
        );
        assert!(sub.subpage("inner").is_some());

        layout.host_size = (800.0, 600.0);
        let document = panel_view(&mut layout, &serde_json::json!({}));
        for name in [
            "settings/__surface",
            "settings/inner/__surface",
            "settings/inner/apply",
        ] {
            assert!(
                document.regions.iter().any(|region| region.name == name),
                "{name} 应登记命中区域"
            );
        }
        // 内层面板落在父面板内容区里；元素坐标相对父面板的滚动客户区。
        assert!(
            has_panel_at(&document.elements, (20.0, 30.0, 220.0, 160.0)),
            "内层面板应画在父面板内容区里"
        );
    }

    #[test]
    fn active_panel_drag_resize_and_collapse() {
        let mut layout = panel_layout();
        layout.host_size = (640.0, 480.0);

        // 标题栏拖动。
        layout.start_panel_press(100.0, 70.0);
        layout.move_panel(140.0, 100.0);
        layout.finish_panel_press();
        assert_eq!(
            layout.active_panel_rect("settings"),
            Some((80.0, 90.0, 320.0, 240.0))
        );
        let events = layout.take_events();
        assert!(matches!(
            events.as_slice(),
            [LayoutEvent::ActivePanelChanged {
                width: 320.0,
                height: 240.0,
                collapsed: false,
                ..
            }]
        ));

        // 右下角缩放。
        layout.start_panel_press(398.0, 328.0);
        layout.move_panel(418.0, 338.0);
        layout.finish_panel_press();
        assert_eq!(
            layout.active_panel_rect("settings"),
            Some((80.0, 90.0, 340.0, 250.0))
        );

        // 收缩为胶囊，再点开恢复宽高。
        layout.start_panel_press(80.0 + 340.0 - 20.0, 90.0 + 16.0);
        layout.finish_panel_press();
        assert_eq!(layout.active_panel_collapsed("settings"), Some(true));
        assert_eq!(
            layout.active_panel_rect("settings"),
            Some((80.0, 90.0, COLLAPSED_WIDTH, COLLAPSED_HEIGHT))
        );
        layout.start_panel_press(80.0 + COLLAPSED_WIDTH * 0.5, 90.0 + COLLAPSED_HEIGHT * 0.5);
        layout.finish_panel_press();
        assert_eq!(layout.active_panel_collapsed("settings"), Some(false));
        assert_eq!(
            layout.active_panel_rect("settings"),
            Some((80.0, 90.0, 340.0, 250.0))
        );
    }

    #[test]
    fn active_panels_clamp_to_host_and_raise_on_press() {
        let mut layout = AppLayout::parse_with_sources(
            r#"{
                "page": { "children": [
                    { "type": "active_panel", "name": "a", "src": "sub.json",
                      "x": 10, "y": 10, "width": 300, "height": 200 },
                    { "type": "active_panel", "name": "b", "src": "sub.json",
                      "x": 60, "y": 60, "width": 300, "height": 200 }
                ] }
            }"#,
            &[("sub.json", r#"{ "page": { "children": [] } }"#)],
        )
        .expect("两个面板");

        layout.host_size = (640.0, 480.0);
        assert_eq!(layout.state.panel_order, ["a", "b"]);
        // 30,30 只落在 a 里，按下后 a 应移到末尾置顶。
        layout.start_panel_press(30.0, 30.0);
        assert_eq!(layout.state.panel_order, ["b", "a"]);
        layout.finish_panel_press();

        layout.host_size = (200.0, 150.0);
        layout.clamp_all_panels();
        assert_eq!(
            layout.active_panel_rect("a"),
            Some((0.0, 0.0, 200.0, 150.0))
        );
    }

    #[test]
    fn active_panel_programmatic_api_keeps_expanded_size() {
        let mut layout = panel_layout();
        layout.host_size = (640.0, 480.0);
        assert!(layout.set_active_panel_collapsed("settings", true));
        assert!(layout.set_active_panel_rect("settings", (100.0, 120.0, 400.0, 300.0)));
        assert_eq!(
            layout.active_panel_rect("settings"),
            Some((100.0, 120.0, COLLAPSED_WIDTH, COLLAPSED_HEIGHT))
        );
        assert!(layout.set_active_panel_collapsed("settings", false));
        assert_eq!(
            layout.active_panel_rect("settings"),
            Some((100.0, 120.0, 400.0, 300.0))
        );
        assert_eq!(layout.active_panel_rect("missing"), None);
        assert!(!layout.set_active_panel_collapsed("missing", true));
    }

    #[test]
    fn active_panel_events_and_popups_recurse() {
        let mut layout = panel_layout();
        layout
            .state
            .panels
            .get_mut("settings")
            .expect("面板")
            .layout
            .state
            .events
            .push(LayoutEvent::ListSelected {
                name: "settings/items".to_owned(),
                index: 0,
            });
        let events = layout.take_events();
        assert!(matches!(
            events.as_slice(),
            [LayoutEvent::ListSelected { name, index: 0 }] if name == "settings/items"
        ));
    }

    #[test]
    fn active_panel_title_supports_binding() {
        let main = r##"{
            "page": { "children": [{
                "type": "active_panel",
                "name": "settings",
                "title": "{{panel_title}}",
                "src": "sub.json"
            }] }
        }"##;
        let sub = r#"{ "page": { "children": [] } }"#;
        let mut layout =
            AppLayout::parse_with_sources(main, &[("sub.json", sub)]).expect("标题绑定布局");
        let errors = layout
            .validate_data(&serde_json::json!({}))
            .expect_err("缺 panel_title");
        assert!(
            errors[0].location.contains("active_panel settings"),
            "{errors:?}"
        );
        layout
            .validate_data(&serde_json::json!({ "panel_title": "动态标题" }))
            .expect("类型匹配");
        let document = panel_view(
            &mut layout,
            &serde_json::json!({ "panel_title": "动态标题" }),
        );
        assert!(contains_text(&document.elements, "动态标题"));
    }

    #[test]
    fn active_panel_can_be_added_and_removed_at_runtime() {
        let mut layout = panel_layout();
        assert!(layout.remove_active_panel("settings"));
        assert!(!layout.remove_active_panel("settings"));
        assert_eq!(layout.active_panel_rect("settings"), None);

        let mut options = ActivePanelOptions::new("settings", "settings.json");
        options.x = 10.0;
        options.y = 20.0;
        options.width = 300.0;
        options.height = 200.0;
        layout.add_active_panel(options.clone()).expect("重新添加");
        assert_eq!(
            layout.active_panel_rect("settings"),
            Some((10.0, 20.0, 300.0, 200.0))
        );
        let error = layout.add_active_panel(options).expect_err("重名应报错");
        assert!(error.to_string().contains("已存在"), "{error}");
    }

    #[test]
    fn active_panel_content_scrolls_when_taller_than_the_panel() {
        let main = r##"{
            "page": { "children": [{
                "type": "active_panel",
                "name": "settings",
                "src": "sub.json",
                "x": 40,
                "y": 60,
                "width": 320,
                "height": 140
            }] }
        }"##;
        let mut rows = String::new();
        for index in 0..30 {
            rows.push_str(&format!(
                r#"{{ "type": "label", "text": "第 {index} 行" }},"#
            ));
        }
        let sub = format!(
            r#"{{ "page": {{ "layout": {{ "direction": "column", "gap": 8, "padding": 14 }}, "children": [{}] }} }}"#,
            rows.trim_end_matches(',')
        );
        let mut layout =
            AppLayout::parse_with_sources(main, &[("sub.json", sub.as_str())]).expect("长内容面板");
        layout.host_size = (640.0, 480.0);
        let document = panel_view(&mut layout, &serde_json::json!({}));
        let target = document
            .scroll_targets
            .iter()
            .find(|target| target.name == "settings/__content")
            .expect("面板内容应登记滚动目标");
        assert!(target.max > 0.0, "内容高于面板时应可滚动");
    }

    #[test]
    fn dragging_snaps_to_window_edges() {
        let mut layout = panel_layout();
        layout.host_size = (640.0, 480.0);
        // 右边缘离窗口右侧 10 点，应吸附到 x = 640 - 320。
        layout.start_panel_press(100.0, 70.0);
        layout.move_panel(370.0, 70.0);
        layout.finish_panel_press();
        assert_eq!(
            layout.active_panel_rect("settings"),
            Some((320.0, 60.0, 320.0, 240.0))
        );

        // 左 / 上边缘吸附。
        layout.start_panel_press(400.0, 80.0);
        layout.move_panel(20.0, 20.0);
        layout.finish_panel_press();
        assert_eq!(
            layout.active_panel_rect("settings"),
            Some((0.0, 0.0, 320.0, 240.0))
        );
    }

    #[test]
    fn panel_cursor_follows_resize_edges() {
        let layout = panel_layout();
        assert_eq!(
            layout.panel_cursor(40.0, 60.0),
            Some(CursorKind::SizeNwse),
            "左上角"
        );
        assert_eq!(
            layout.panel_cursor(358.0, 298.0),
            Some(CursorKind::SizeNwse),
            "右下角"
        );
        assert_eq!(
            layout.panel_cursor(358.0, 62.0),
            Some(CursorKind::SizeNesw),
            "右上角"
        );
        assert_eq!(
            layout.panel_cursor(200.0, 62.0),
            Some(CursorKind::SizeNs),
            "上边"
        );
        assert_eq!(
            layout.panel_cursor(42.0, 180.0),
            Some(CursorKind::SizeEw),
            "左边"
        );
        assert_eq!(layout.panel_cursor(200.0, 180.0), None, "内容区");
        assert_eq!(layout.panel_cursor(1000.0, 10.0), None, "面板外");
    }

    #[test]
    fn dragging_docks_to_half_screen_near_edges() {
        let mut layout = panel_layout();
        layout.host_size = (640.0, 480.0);
        layout.start_panel_press(100.0, 70.0);
        layout.move_panel(200.0, 70.0);
        layout.finish_panel_press_at(Some((4.0, 200.0)));
        assert_eq!(
            layout.active_panel_rect("settings"),
            Some((0.0, 0.0, 320.0, 300.0)),
            "左边缘停靠成半屏（高度受 max_height 限制）"
        );

        layout.start_panel_press(200.0, 10.0);
        layout.move_panel(400.0, 200.0);
        layout.finish_panel_press_at(Some((300.0, 2.0)));
        assert_eq!(
            layout.active_panel_rect("settings"),
            Some((0.0, 0.0, 400.0, 300.0)),
            "顶部停靠铺满（尺寸受 max_width / max_height 限制）"
        );
    }

    #[test]
    fn dragging_snaps_to_other_panel_edges() {
        let mut layout = AppLayout::parse_with_sources(
            r#"{
                "page": { "children": [
                    { "type": "active_panel", "name": "a", "src": "sub.json",
                      "x": 0, "y": 0, "width": 200, "height": 150 },
                    { "type": "active_panel", "name": "b", "src": "sub.json",
                      "x": 300, "y": 0, "width": 200, "height": 150 }
                ] }
            }"#,
            &[("sub.json", r#"{ "page": { "children": [] } }"#)],
        )
        .expect("两个面板");
        layout.host_size = (800.0, 600.0);
        // a 的右边缘离 b 的左边缘 5 点，应吸附成正好相接。
        layout.start_panel_press(20.0, 10.0);
        layout.move_panel(115.0, 10.0);
        layout.finish_panel_press();
        assert_eq!(
            layout.active_panel_rect("a"),
            Some((100.0, 0.0, 200.0, 150.0))
        );
    }

    #[test]
    fn dragging_ignores_far_away_panel_edges() {
        let mut layout = AppLayout::parse_with_sources(
            r#"{
                "page": { "children": [
                    { "type": "active_panel", "name": "a", "src": "sub.json",
                      "x": 0, "y": 0, "width": 200, "height": 150 },
                    { "type": "active_panel", "name": "b", "src": "sub.json",
                      "x": 107, "y": 500, "width": 200, "height": 150 }
                ] }
            }"#,
            &[("sub.json", r#"{ "page": { "children": [] } }"#)],
        )
        .expect("两个面板");
        layout.host_size = (800.0, 800.0);
        // b 在很下方；它的左边缘坐标虽然接近，但不能把 a 横向吸过去。
        layout.start_panel_press(20.0, 10.0);
        layout.move_panel(115.0, 10.0);
        layout.finish_panel_press();
        assert_eq!(
            layout.active_panel_rect("a"),
            Some((95.0, 0.0, 200.0, 150.0))
        );
    }

    #[test]
    fn expand_animation_shows_the_frame_before_filling_content() {
        let main = r##"{
            "page": { "children": [{
                "type": "active_panel", "name": "settings", "src": "sub.json",
                "x": 40, "y": 60, "width": 320, "height": 240
            }] }
        }"##;
        let sub = r##"{
            "page": { "children": [
                { "type": "text_edit", "name": "input", "text": "x" }
            ] }
        }"##;
        let mut layout =
            AppLayout::parse_with_sources(main, &[("sub.json", sub)]).expect("面板布局");
        layout.host_size = (640.0, 480.0);
        layout.set_active_panel_collapsed("settings", true);

        layout.start_panel_press(72.0, 74.0);
        layout.finish_panel_press();
        assert_eq!(layout.active_panel_collapsed("settings"), Some(false));
        assert!(layout.has_panel_animation(), "启动动画后要安排下一帧");
        let panel = &layout.state.panels["settings"];
        assert!(!panel.content_ready, "展开动画期间只画外框");

        let animation = layout.state.panels["settings"]
            .animation
            .as_ref()
            .expect("展开动画");
        let end = animation.started + animation.duration + Duration::from_millis(1);
        layout.finish_panel_animations(end);
        assert!(layout.state.panels["settings"].content_ready);
        assert!(
            layout.state.panels["settings"].fade_started.is_some(),
            "展开完成后内容开始淡入"
        );

        let fade = layout.state.panels["settings"]
            .fade_started
            .expect("淡入起点");
        layout.finish_panel_animations(fade + PANEL_CONTENT_FADE + Duration::from_millis(1));
        assert!(layout.state.panels["settings"].fade_started.is_none());
    }

    #[test]
    fn panel_snapshot_round_trips_order_geometry_and_nested_state() {
        let main = r##"{
            "page": {
                "layout": { "direction": "column" },
                "children": [
                    { "type": "active_panel", "name": "settings", "src": "settings.json",
                      "x": 40, "y": 60, "width": 320, "height": 240,
                      "max_width": 700, "max_height": 500 },
                    { "type": "active_panel", "name": "notes", "src": "sub.json",
                      "x": 400, "y": 200, "width": 200, "height": 150 }
                ]
            }
        }"##;
        let settings = r##"{
            "page": { "children": [{
                "type": "active_panel", "name": "inner", "src": "sub.json",
                "x": 10, "y": 10, "width": 180, "height": 120
            }] }
        }"##;
        let sub = r#"{ "page": { "children": [] } }"#;
        let sources = [("settings.json", settings), ("sub.json", sub)];
        let mut layout = AppLayout::parse_with_sources(main, &sources).expect("布局");
        layout.host_size = (800.0, 600.0);
        // 把 notes 提到最上层后再按设置面板，验证顺序也进了快照。
        layout.start_panel_press(410.0, 210.0);
        layout.finish_panel_press();
        layout.start_panel_press(100.0, 70.0);
        layout.finish_panel_press();
        layout.set_active_panel_rect("settings", (10.0, 20.0, 300.0, 200.0));
        layout.set_active_panel_collapsed("settings", true);
        let sub = layout.subpage_mut("settings").expect("子页面");
        sub.set_active_panel_rect("inner", (5.0, 6.0, 160.0, 110.0));
        sub.set_active_panel_visible("inner", false);

        let snapshot = layout.panel_snapshot();
        assert_eq!(snapshot.order, ["notes", "settings"]);
        let text = serde_json::to_string(&snapshot).expect("序列化快照");
        let decoded: PanelLayoutSnapshot = serde_json::from_str(&text).expect("反序列化快照");
        assert_eq!(decoded, snapshot);

        let mut restored = AppLayout::parse_with_sources(main, &sources).expect("新布局");
        restored.host_size = (800.0, 600.0);
        restored.apply_panel_snapshot(&decoded);
        assert_eq!(restored.panel_snapshot(), decoded);
        assert_eq!(restored.active_panel_collapsed("settings"), Some(true));
        assert_eq!(
            restored.active_panel_rect("settings"),
            Some((10.0, 20.0, COLLAPSED_WIDTH, COLLAPSED_HEIGHT))
        );
        let sub = restored.subpage("settings").expect("子页面");
        assert_eq!(sub.active_panel_visible("inner"), Some(false));
        assert_eq!(
            sub.active_panel_rect("inner"),
            Some((5.0, 6.0, 160.0, 110.0))
        );
    }

    #[test]
    fn collapse_and_expand_animate_without_changing_logical_state() {
        let mut layout = panel_layout();
        layout.host_size = (640.0, 480.0);
        layout.start_panel_press(340.0, 76.0);
        layout.finish_panel_press();
        assert_eq!(layout.active_panel_collapsed("settings"), Some(true));
        assert_eq!(
            layout.active_panel_rect("settings"),
            Some((40.0, 60.0, COLLAPSED_WIDTH, COLLAPSED_HEIGHT))
        );

        let panel = &layout.state.panels["settings"];
        let animation = panel.animation.as_ref().expect("收缩应有动画");
        let mid = animation.started + animation.duration / 2;
        let visual = panel.visual_rect(mid);
        assert!(visual.width > COLLAPSED_WIDTH && visual.width < 320.0);
        assert!(!panel.visual_collapsed(mid), "动画期间仍画展开面板");
        let end = animation.started + animation.duration + Duration::from_millis(1);
        assert_eq!(panel.visual_rect(end), panel.rect);
        assert!(panel.visual_collapsed(end));
    }
    #[test]
    fn self_drawn_text_edit_builds_and_handles_typing() {
        let mut layout = AppLayout::parse(
            r#"{
                "page": { "children": [
                    { "type": "text_edit", "name": "input", "text": "ab" }
                ] }
            }"#,
        )
        .expect("text edit layout");
        layout.host_size = (400.0, 200.0);
        let data = serde_json::json!({});
        let document = panel_view(&mut layout, &data);
        assert!(document.regions.iter().any(|region| region.name == "input"));

        layout.handle_self_drawn_text(
            false,
            false,
            None,
            (0.0, 0.0),
            &AppEvent::RegionClicked("input".to_owned()),
        );
        assert_eq!(layout.state.focused_text.as_deref(), Some("input"));
        assert!(layout.handle_self_drawn_text(
            false,
            false,
            None,
            (0.0, 0.0),
            &AppEvent::Text("c".to_owned())
        ));
        assert_eq!(
            layout.state.text_edits["input"].editor.borrow().text(),
            "abc"
        );
        let events = layout.take_events();
        assert!(events.iter().any(|event| matches!(
            event,
            LayoutEvent::TextChanged { name, text } if name == "input" && text == "abc"
        )));
    }

    #[test]
    fn editable_drop_down_button_uses_self_drawn_editor() {
        let mut layout = AppLayout::parse(
            r#"{
                "page": { "children": [
                    { "type": "drop_down_button", "name": "pick", "text": "ab",
                      "editable": true, "width": 180 }
                ] }
            }"#,
        )
        .expect("editable drop down layout");
        layout.host_size = (400.0, 200.0);
        let _ = panel_view(&mut layout, &serde_json::json!({}));
        assert!(layout.state.text_edits.contains_key("pick/edit"));
        layout.handle_self_drawn_text(
            false,
            false,
            None,
            (0.0, 0.0),
            &AppEvent::RegionClicked("pick/edit".to_owned()),
        );
        assert_eq!(layout.state.focused_text.as_deref(), Some("pick/edit"));
        assert!(layout.handle_self_drawn_text(
            false,
            false,
            None,
            (0.0, 0.0),
            &AppEvent::Text("c".to_owned())
        ));
        assert_eq!(
            layout.state.text_edits["pick/edit"].editor.borrow().text(),
            "abc"
        );
    }

    #[test]
    fn editable_combo_box_registers_its_editor() {
        let mut layout = AppLayout::parse(
            r#"{
                "page": { "children": [
                    { "type": "combo_box", "name": "pick",
                      "items": ["apple", "banana"], "editable": true }
                ] }
            }"#,
        )
        .expect("editable combo layout");
        layout.host_size = (400.0, 200.0);
        let _ = panel_view(&mut layout, &serde_json::json!({}));
        assert!(layout.state.text_edits.contains_key("pick/edit"));
    }

    #[test]
    fn self_drawn_text_box_supports_vertical_and_line_keys() {
        let mut layout = AppLayout::parse(
            r#"{
                "page": { "children": [
                    { "type": "text_box", "name": "input", "text": "abc\ndef\nghi", "height": 100 }
                ] }
            }"#,
        )
        .expect("text box layout");
        layout.host_size = (400.0, 200.0);
        panel_view(&mut layout, &serde_json::json!({}));
        layout.handle_self_drawn_text(
            false,
            false,
            None,
            (0.0, 0.0),
            &AppEvent::RegionClicked("input".to_owned()),
        );
        layout.state.text_edits["input"]
            .editor
            .borrow_mut()
            .set_cursor(cloud_ui_text::Cursor::at(0));
        panel_view(&mut layout, &serde_json::json!({}));

        let down = AppEvent::Key {
            vk: 0x28,
            pressed: true,
        };
        assert!(layout.handle_self_drawn_text(false, false, None, (0.0, 0.0), &down));
        assert_eq!(
            layout.state.text_edits["input"]
                .editor
                .borrow()
                .cursor()
                .caret,
            4
        );
        panel_view(&mut layout, &serde_json::json!({}));

        let end = AppEvent::Key {
            vk: 0x23,
            pressed: true,
        };
        assert!(layout.handle_self_drawn_text(false, false, None, (0.0, 0.0), &end));
        assert_eq!(
            layout.state.text_edits["input"]
                .editor
                .borrow()
                .cursor()
                .caret,
            7
        );

        let ctrl_end = AppEvent::Key {
            vk: 0x23,
            pressed: true,
        };
        assert!(layout.handle_self_drawn_text(false, true, None, (0.0, 0.0), &ctrl_end));
        assert_eq!(
            layout.state.text_edits["input"]
                .editor
                .borrow()
                .cursor()
                .caret,
            11
        );
    }

    #[test]
    fn text_box_defaults_to_rich_text_and_accepts_emoji() {
        let mut layout = AppLayout::parse(
            r#"{
                "page": { "children": [
                    { "type": "text_box", "name": "notes", "text": "" }
                ] }
            }"#,
        )
        .expect("text box layout");
        layout.host_size = (400.0, 200.0);
        panel_view(&mut layout, &serde_json::json!({}));
        let state = &layout.state.text_edits["notes"];
        assert_eq!(state.style.text_type, TextType::RichText);
        assert!(!state.style.ligature, "ligature 缺省关闭");
        assert!(state.editor.borrow_mut().insert("😀"));
        assert_eq!(state.editor.borrow().text(), "😀");
    }

    #[test]
    fn text_edit_text_type_parses_and_validates() {
        let cases = [
            (0, TextType::PureText),
            (1, TextType::NumericText),
            (2, TextType::PasswordText),
            (3, TextType::RichText),
        ];
        for (index, expected) in cases {
            let json = format!(
                r#"{{ "page": {{ "children": [ {{ "type": "text_edit", "name": "input", "text": "", "text_type": {index} }} ] }} }}"#
            );
            let mut layout = AppLayout::parse(&json).expect("text_type");
            layout.host_size = (400.0, 200.0);
            panel_view(&mut layout, &serde_json::json!({}));
            assert_eq!(layout.state.text_edits["input"].style.text_type, expected);
        }

        let bad = r#"{ "page": { "children": [
            { "type": "text_edit", "name": "input", "text": "", "text_type": 4 }
        ] } }"#;
        assert!(AppLayout::parse(bad).is_err(), "text_type 只接受 0-3");

        let old = r#"{ "page": { "children": [
            { "type": "text_edit", "name": "input", "text": "", "numeric_mode": true }
        ] } }"#;
        assert!(
            AppLayout::parse(old).is_err(),
            "numeric_mode 已并入 text_type"
        );
    }

    #[test]
    fn text_edit_json_supports_font_family_and_ligature() {
        let mut layout = AppLayout::parse(
            r#"{
                "page": { "children": [
                    { "type": "text_edit", "name": "input", "text": "",
                      "font_family": "Cascadia Code", "ligature": true }
                ] }
            }"#,
        )
        .expect("text edit layout");
        layout.host_size = (400.0, 200.0);
        panel_view(&mut layout, &serde_json::json!({}));
        let state = &layout.state.text_edits["input"];
        assert_eq!(state.style.family.as_deref(), Some("Cascadia Code"));
        assert!(state.style.ligature);
    }

    #[test]
    fn text_edit_json_attrs_reach_style_and_editor() {
        let mut layout = AppLayout::parse(
            r#"{
                "page": { "children": [
                    { "type": "text_edit", "name": "input", "text": "",
                      "read_only": true, "integer_range": [0, 255],
                      "placeholder": "输入", "text_type": 2, "max_length": 6 }
                ] }
            }"#,
        )
        .expect("text edit layout");
        layout.host_size = (400.0, 200.0);
        panel_view(&mut layout, &serde_json::json!({}));
        let state = &layout.state.text_edits["input"];
        assert!(state.style.read_only);
        assert_eq!(state.style.integer_range, Some((0, 255)));
        assert_eq!(state.style.text_type, TextType::PasswordText);
        assert_eq!(state.style.max_length, Some(6));
        assert_eq!(state.style.placeholder, "输入");
        assert!(state.editor.borrow().is_password());
    }

    #[test]
    fn text_edit_read_only_ignores_typing_from_json() {
        let mut layout = AppLayout::parse(
            r#"{
                "page": { "children": [
                    { "type": "text_edit", "name": "input", "text": "ab", "read_only": true }
                ] }
            }"#,
        )
        .expect("text edit layout");
        layout.host_size = (400.0, 200.0);
        panel_view(&mut layout, &serde_json::json!({}));
        layout.handle_self_drawn_text(
            false,
            false,
            None,
            (0.0, 0.0),
            &AppEvent::RegionClicked("input".to_owned()),
        );
        layout.handle_self_drawn_text(
            false,
            false,
            None,
            (0.0, 0.0),
            &AppEvent::Text("x".to_owned()),
        );
        assert_eq!(
            layout.state.text_edits["input"].editor.borrow().text(),
            "ab"
        );
    }

    #[test]
    fn triple_click_in_text_edit_selects_all() {
        let mut layout = AppLayout::parse(
            r#"{
                "page": { "children": [
                    { "type": "text_edit", "name": "input", "text": "abcd" }
                ] }
            }"#,
        )
        .expect("text edit layout");
        layout.host_size = (400.0, 200.0);
        panel_view(&mut layout, &serde_json::json!({}));
        let content = layout.state.text_edits["input"].geometry.content.get();
        let point = (content.x + 2.0, content.y + 2.0);
        for _ in 0..3 {
            layout.press_text_edit(point, None, false);
        }
        let editor = layout.state.text_edits["input"].editor.borrow();
        assert_eq!(editor.cursor().selection(), 0..4);
    }

    #[test]
    fn tab_moves_focus_between_text_edits() {
        let mut layout = AppLayout::parse(
            r#"{
                "page": { "layout": { "direction": "column" }, "children": [
                    { "type": "text_edit", "name": "first", "text": "" },
                    { "type": "text_edit", "name": "second", "text": "" }
                ] }
            }"#,
        )
        .expect("text edit layout");
        layout.host_size = (400.0, 200.0);
        panel_view(&mut layout, &serde_json::json!({}));
        let tab = AppEvent::Key {
            vk: 0x09,
            pressed: true,
        };
        layout.focus_text("first");
        assert!(layout.handle_self_drawn_text(false, false, None, (0.0, 0.0), &tab));
        assert_eq!(layout.state.focused_text.as_deref(), Some("second"));
        assert!(layout.handle_self_drawn_text(true, false, None, (0.0, 0.0), &tab));
        assert_eq!(layout.state.focused_text.as_deref(), Some("first"));
    }

    #[test]
    fn double_click_drag_extends_by_word() {
        let mut layout = AppLayout::parse(
            r#"{
                "page": { "children": [
                    { "type": "text_edit", "name": "input", "text": "one two" }
                ] }
            }"#,
        )
        .expect("text edit layout");
        layout.host_size = (400.0, 200.0);
        panel_view(&mut layout, &serde_json::json!({}));
        let content = layout.state.text_edits["input"].geometry.content.get();
        let point = (content.x + 2.0, content.y + 2.0);
        layout.press_text_edit(point, None, false);
        layout.press_text_edit(point, None, false);
        let editor = layout.state.text_edits["input"].editor.borrow();
        assert_eq!(editor.cursor().selection(), 0..3);
        drop(editor);

        let moved = AppEvent::MouseMoved {
            x: content.x + content.width - 1.0,
            y: content.y + 2.0,
        };
        layout.handle_self_drawn_text(false, false, None, (0.0, 0.0), &moved);
        let editor = layout.state.text_edits["input"].editor.borrow();
        assert_eq!(editor.cursor().selection(), 0..7);
    }

    #[test]
    fn shift_click_extends_text_selection() {
        let mut layout = AppLayout::parse(
            r#"{
                "page": { "children": [
                    { "type": "text_edit", "name": "input", "text": "abcd" }
                ] }
            }"#,
        )
        .expect("text edit layout");
        layout.host_size = (400.0, 200.0);
        panel_view(&mut layout, &serde_json::json!({}));
        let content = layout.state.text_edits["input"].geometry.content.get();
        layout.press_text_edit((content.x + 1.0, content.y + 2.0), None, false);
        layout.press_text_edit(
            (content.x + content.width - 1.0, content.y + 2.0),
            None,
            true,
        );
        let editor = layout.state.text_edits["input"].editor.borrow();
        assert_eq!(editor.cursor().selection(), 0..4);
    }

    #[test]
    fn dragging_outside_text_box_scrolls_it() {
        let mut layout = AppLayout::parse(
            r#"{
                "page": { "children": [
                    { "type": "text_box", "name": "input", "height": 60,
                      "text": "0\n1\n2\n3\n4\n5\n6\n7" }
                ] }
            }"#,
        )
        .expect("text box layout");
        layout.host_size = (400.0, 200.0);
        panel_view(&mut layout, &serde_json::json!({}));
        let content = layout.state.text_edits["input"].geometry.content.get();
        layout.press_text_edit((content.x + 2.0, content.y + 2.0), None, false);
        assert!(layout.state.text_edits["input"].geometry.scroll.get() == 0.0);
        let outside = AppEvent::MouseMoved {
            x: content.x + 2.0,
            y: content.y + content.height + 20.0,
        };
        layout.handle_self_drawn_text(false, false, None, (0.0, 0.0), &outside);
        assert!(layout.state.text_edits["input"].geometry.scroll.get() > 0.0);
    }

    #[test]
    fn self_drawn_text_edit_mouse_positions_and_drags() {
        let mut layout = AppLayout::parse(
            r#"{
                "page": { "children": [
                    { "type": "text_edit", "name": "input", "text": "abcd" }
                ] }
            }"#,
        )
        .expect("text edit layout");
        layout.host_size = (400.0, 200.0);
        panel_view(&mut layout, &serde_json::json!({}));
        let content = layout.state.text_edits["input"].geometry.content.get();
        let press = AppEvent::MouseButton {
            button: MouseButton::Left,
            pressed: true,
            x: content.x + 2.0,
            y: content.y + 2.0,
        };
        layout.handle_self_drawn_text(false, false, None, (0.0, 0.0), &press);
        assert_eq!(layout.state.focused_text.as_deref(), Some("input"));
        assert!(layout.state.text_drag.is_some());

        let pointer = content.x + 40.0;
        let moved = AppEvent::MouseMoved {
            x: pointer,
            y: content.y + 2.0,
        };
        assert!(layout.handle_self_drawn_text(false, false, None, (0.0, 0.0), &moved));
        let editor = layout.state.text_edits["input"].editor.borrow();
        assert!(editor.cursor().has_selection());
        assert_eq!(editor.cursor().selection().end, editor.text().len());
    }
    #[test]
    fn self_drawn_text_edit_ime_preedit_and_commit() {
        let mut layout = AppLayout::parse(
            r#"{
                "page": { "children": [
                    { "type": "text_edit", "name": "input", "text": "ab" }
                ] }
            }"#,
        )
        .expect("text edit layout");
        layout.host_size = (400.0, 200.0);
        panel_view(&mut layout, &serde_json::json!({}));
        layout.handle_self_drawn_text(
            false,
            false,
            None,
            (0.0, 0.0),
            &AppEvent::RegionClicked("input".to_owned()),
        );
        assert!(layout.handle_self_drawn_text(
            false,
            false,
            None,
            (0.0, 0.0),
            &AppEvent::ImePreedit("ni".to_owned())
        ));
        {
            let editor = layout.state.text_edits["input"].editor.borrow();
            // IMM32 组合串当正文插入：文本参与排版，光标在组合串末尾。
            assert_eq!(editor.text(), "abni");
            assert_eq!(editor.cursor().caret, 4);
            assert!(editor.preedit().is_none());
        }
        assert!(layout.handle_self_drawn_text(
            false,
            false,
            None,
            (0.0, 0.0),
            &AppEvent::ImeCommit("你".to_owned())
        ));
        {
            let editor = layout.state.text_edits["input"].editor.borrow();
            assert_eq!(editor.text(), "ab你");
            assert!(editor.preedit().is_none());
        }
        assert!(layout.take_events().iter().any(|event| matches!(
            event,
            LayoutEvent::TextChanged { name, text } if name == "input" && text == "ab你"
        )));
    }
    #[test]
    fn ime_preedit_updates_replace_the_previous_composition() {
        let mut layout = AppLayout::parse(
            r#"{
                "page": { "children": [
                    { "type": "text_edit", "name": "input", "text": "ab" }
                ] }
            }"#,
        )
        .expect("text edit layout");
        layout.host_size = (400.0, 200.0);
        panel_view(&mut layout, &serde_json::json!({}));
        layout.handle_self_drawn_text(
            false,
            false,
            None,
            (0.0, 0.0),
            &AppEvent::RegionClicked("input".to_owned()),
        );
        for (preedit, expected) in [("n", "abn"), ("ni", "abni"), ("nih", "abnih")] {
            assert!(layout.handle_self_drawn_text(
                false,
                false,
                None,
                (0.0, 0.0),
                &AppEvent::ImePreedit(preedit.to_owned())
            ));
            let editor = layout.state.text_edits["input"].editor.borrow();
            assert_eq!(editor.text(), expected);
            assert_eq!(editor.cursor().caret, expected.len());
            assert!(editor.preedit().is_none());
        }
        // 取消组合：整段组合串删掉，回到原文。
        assert!(layout.handle_self_drawn_text(
            false,
            false,
            None,
            (0.0, 0.0),
            &AppEvent::ImeCancel
        ));
        let editor = layout.state.text_edits["input"].editor.borrow();
        assert_eq!(editor.text(), "ab");
    }
    #[test]
    fn tsf_store_offsets_are_bytes_not_utf16() {
        let mut layout = AppLayout::parse(
            r#"{
                "page": { "children": [
                    { "type": "text_edit", "name": "input", "text": "云朵" }
                ] }
            }"#,
        )
        .expect("text edit layout");
        layout.host_size = (400.0, 200.0);
        panel_view(&mut layout, &serde_json::json!({}));
        layout.handle_self_drawn_text(
            false,
            false,
            None,
            (0.0, 0.0),
            &AppEvent::RegionClicked("input".to_owned()),
        );
        // “云你好朵”：光标在“你”之后，字节偏移 3+6=9。
        assert!(layout.handle_self_drawn_text(
            false,
            false,
            None,
            (0.0, 0.0),
            &AppEvent::ImeStore {
                name: "input".to_owned(),
                text: "云你好朵".to_owned(),
                anchor: 9,
                caret: 9,
            },
        ));
        let editor = layout.state.text_edits["input"].editor.borrow();
        assert_eq!(editor.text(), "云你好朵");
        assert_eq!(editor.cursor().caret, 9, "偏移按字节解释，不能再当 UTF-16");
    }
    #[test]
    fn numeric_text_edit_disables_ime_and_rejects_letters() {
        let mut layout = AppLayout::parse(
            r#"{
                "page": { "children": [
                    { "type": "text_edit", "name": "count", "text": "1", "text_type": 1 },
                    { "type": "text_edit", "name": "text", "text": "a" }
                ] }
            }"#,
        )
        .expect("layout");
        layout.host_size = (400.0, 200.0);
        panel_view(&mut layout, &serde_json::json!({}));
        layout.handle_self_drawn_text(
            false,
            false,
            None,
            (0.0, 0.0),
            &AppEvent::RegionClicked("count".to_owned()),
        );
        assert_eq!(
            layout.state.text_edits["count"].text_type,
            TextType::NumericText
        );
        assert!(
            layout.text_caret_area().is_none(),
            "数字模式不上报 IME 光标"
        );
        assert!(layout.handle_self_drawn_text(
            false,
            false,
            None,
            (0.0, 0.0),
            &AppEvent::Text("2".to_owned())
        ));
        assert!(layout.handle_self_drawn_text(
            false,
            false,
            None,
            (0.0, 0.0),
            &AppEvent::Text("a".to_owned())
        ));
        assert_eq!(
            layout.state.text_edits["count"].editor.borrow().text(),
            "12"
        );

        layout.handle_self_drawn_text(
            false,
            false,
            None,
            (0.0, 0.0),
            &AppEvent::RegionClicked("text".to_owned()),
        );
        assert!(layout.text_caret_area().is_some(), "普通编辑框仍接 IME");
    }
    #[test]
    fn blur_clears_selection_by_default() {
        let mut layout = AppLayout::parse(
            r#"{
                "page": { "children": [
                    { "type": "text_edit", "name": "input", "text": "abc" },
                    { "type": "text_button", "name": "other", "text": "x" }
                ] }
            }"#,
        )
        .expect("layout");
        layout.host_size = (400.0, 200.0);
        panel_view(&mut layout, &serde_json::json!({}));
        layout.handle_self_drawn_text(
            false,
            false,
            None,
            (0.0, 0.0),
            &AppEvent::RegionClicked("input".to_owned()),
        );
        layout.state.text_edits["input"]
            .editor
            .borrow_mut()
            .select_all();
        layout.handle_self_drawn_text(
            false,
            false,
            None,
            (0.0, 0.0),
            &AppEvent::RegionClicked("other".to_owned()),
        );
        let editor = layout.state.text_edits["input"].editor.borrow();
        assert!(!editor.cursor().has_selection(), "缺省取消选中");
        assert_eq!(editor.cursor().caret, 3, "光标位置保留");
    }
    #[test]
    fn blur_keeps_selection_when_requested_and_parses_style_attributes() {
        let mut layout = AppLayout::parse(
            r##"{
                "page": { "children": [
                    { "type": "text_edit", "name": "input", "text": "abc",
                      "keep_selection_on_blur": true,
                      "selection_background": "#11223344",
                      "selection_color": "#FFEEDDCC",
                      "opacity": 0.5,
                      "line_spacing": 10 },
                    { "type": "text_button", "name": "other", "text": "x" }
                ] }
            }"##,
        )
        .expect("layout");
        layout.host_size = (400.0, 200.0);
        panel_view(&mut layout, &serde_json::json!({}));
        layout.handle_self_drawn_text(
            false,
            false,
            None,
            (0.0, 0.0),
            &AppEvent::RegionClicked("input".to_owned()),
        );
        layout.state.text_edits["input"]
            .editor
            .borrow_mut()
            .select_all();
        layout.handle_self_drawn_text(
            false,
            false,
            None,
            (0.0, 0.0),
            &AppEvent::RegionClicked("other".to_owned()),
        );
        let state = &layout.state.text_edits["input"];
        assert!(state.editor.borrow().cursor().has_selection(), "保留选中");
        assert!(state.keep_selection_on_blur);
        assert_eq!(
            state.style.selection_background,
            Some(Color::rgba(0x22, 0x33, 0x44, 0x11)),
            "#AARRGGBB"
        );
        assert_eq!(
            state.style.selection_color,
            Some(Color::rgb(0xEE, 0xDD, 0xCC))
        );
        assert_eq!(state.style.opacity, 128);
        assert_eq!(state.style.line_spacing, 10);
    }
    #[test]
    fn self_drawn_text_edit_applies_tsf_store_event() {
        let mut layout = AppLayout::parse(
            r#"{
                "page": { "children": [
                    { "type": "text_edit", "name": "input", "text": "ab" }
                ] }
            }"#,
        )
        .expect("text edit layout");
        layout.host_size = (400.0, 200.0);
        panel_view(&mut layout, &serde_json::json!({}));
        layout.handle_self_drawn_text(
            false,
            false,
            None,
            (0.0, 0.0),
            &AppEvent::RegionClicked("input".to_owned()),
        );
        // TSF 把组合串写进文本存储，再整段同步回编辑框。
        assert!(layout.handle_self_drawn_text(
            false,
            false,
            None,
            (0.0, 0.0),
            &AppEvent::ImeStore {
                name: "input".to_owned(),
                text: "abni".to_owned(),
                anchor: 4,
                caret: 4,
            },
        ));
        {
            let editor = layout.state.text_edits["input"].editor.borrow();
            assert_eq!(editor.text(), "abni");
            assert_eq!(editor.cursor().caret, 4);
            assert!(editor.preedit().is_none());
        }
        // 只移动选区。
        assert!(layout.handle_self_drawn_text(
            false,
            false,
            None,
            (0.0, 0.0),
            &AppEvent::ImeSelection {
                name: "input".to_owned(),
                anchor: 1,
                caret: 3,
            },
        ));
        {
            let editor = layout.state.text_edits["input"].editor.borrow();
            assert_eq!(editor.cursor().anchor, 1);
            assert_eq!(editor.cursor().caret, 3);
        }
    }

    #[test]
    fn scrollable_page_visibility_skips_hidden_pages() {
        let mut layout = AppLayout::parse(
            r#"{
                "page": { "scroll": false, "children": [
                    {
                        "type": "scrollable_page",
                        "name": "hidden",
                        "height": 100,
                        "visible": false,
                        "children": [{ "type": "label", "text": "隐藏页" }]
                    },
                    {
                        "type": "scrollable_page",
                        "name": "shown",
                        "height": 100,
                        "visible": "{{show_page}}",
                        "children": [{ "type": "label", "text": "显示页" }]
                    }
                ] }
            }"#,
        )
        .expect("可滚动页面可见性布局");

        let hidden = panel_view(&mut layout, &serde_json::json!({ "show_page": false }));
        assert!(!contains_text(&hidden.elements, "隐藏页"));
        assert!(!contains_text(&hidden.elements, "显示页"));

        let shown = panel_view(&mut layout, &serde_json::json!({ "show_page": true }));
        assert!(contains_text(&shown.elements, "显示页"));
        assert!(!contains_text(&shown.elements, "隐藏页"));
    }

    #[test]
    fn scrollable_page_is_visible_by_default() {
        let mut layout = AppLayout::parse(
            r#"{
                "page": { "scroll": false, "children": [
                    {
                        "type": "scrollable_page",
                        "name": "page",
                        "height": 100,
                        "children": [{ "type": "label", "text": "默认可见" }]
                    }
                ] }
            }"#,
        )
        .expect("默认可见的可滚动页面");
        let document = panel_view(&mut layout, &serde_json::json!({}));
        assert!(contains_text(&document.elements, "默认可见"));
    }

    #[test]
    fn scrollable_page_visible_must_be_bool_or_binding() {
        let error = AppLayout::parse(
            r#"{
                "page": { "children": [
                    {
                        "type": "scrollable_page",
                        "name": "page",
                        "height": 100,
                        "visible": "yes",
                        "children": []
                    }
                ] }
            }"#,
        )
        .expect_err("visible 写错");
        assert!(error.to_string().contains("visible"));
    }

    #[test]
    fn hint_box_builds_icon_and_hit_region() {
        let mut layout = AppLayout::parse(
            r##"{
                "page": { "scroll": false, "children": [
                    {
                        "type": "hint_box",
                        "name": "hint",
                        "hint_text": "这是注解",
                        "hint_text_color": "#FF112233",
                        "hint_text_font": { "name": "Microsoft YaHei", "size": 14, "style": "bold" }
                    }
                ] }
            }"##,
        )
        .expect("hint_box 布局");
        let document = build_document(&mut layout, 400.0, 200.0);
        assert!(document.regions.iter().any(|region| region.name == "hint"));
        assert!(layout.state.hints.contains_key("hint"));
    }

    #[test]
    fn hint_box_font_style_must_be_known() {
        let error = AppLayout::parse(
            r##"{
                "page": { "children": [
                    {
                        "type": "hint_box",
                        "name": "hint",
                        "hint_text": "注解",
                        "hint_text_font": { "name": "Microsoft YaHei", "size": 13, "style": "thin" }
                    }
                ] }
            }"##,
        )
        .expect_err("未知字型");
        assert!(error.to_string().contains("hint_text_font.style"));
    }

    #[test]
    fn active_panel_hint_box_is_registered_in_sublayout() {
        let mut layout = AppLayout::parse_with_sources(
            r#"{
                "page": { "children": [
                    { "type": "active_panel", "name": "panel", "src": "sub.json",
                      "x": 0, "y": 0, "width": 300, "height": 200 }
                ] }
            }"#,
            &[(
                "sub.json",
                r#"{
                    "page": { "children": [
                        { "type": "hint_box", "name": "hint", "hint_text": "子页面注解" }
                    ] }
                }"#,
            )],
        )
        .expect("带 hint_box 的子页面");
        let _ = build_document(&mut layout, 800.0, 600.0);
        let panel = &layout.state.panels["panel"];
        assert!(panel.layout.state.hints.contains_key("panel/hint"));
    }

    #[test]
    fn hint_box_requires_text() {
        let error = AppLayout::parse(
            r#"{
                "page": { "children": [
                    { "type": "hint_box", "name": "hint" }
                ] }
            }"#,
        )
        .expect_err("hint_box 缺 hint_text");
        assert!(error.to_string().contains("hint_box"));
    }

    #[test]
    fn scrollable_page_subpage_loads_from_sources() {
        let mut layout = AppLayout::parse_with_sources(
            r#"{
                "page": { "scroll": false, "children": [
                    {
                        "type": "scrollable_page",
                        "name": "page",
                        "height": 100,
                        "subpage": "sub.json"
                    }
                ] }
            }"#,
            &[(
                "sub.json",
                r#"{
                    "page": {
                        "layout": { "direction": "column", "gap": 4 },
                        "children": [{ "type": "label", "text": "子页面内容" }]
                    }
                }"#,
            )],
        )
        .expect("scrollable_page 子页面");
        let document = build_document(&mut layout, 400.0, 200.0);
        assert!(contains_text(&document.elements, "子页面内容"));
    }

    #[test]
    fn scrollable_page_rejects_children_with_subpage() {
        let error = AppLayout::parse_with_sources(
            r#"{
                "page": { "children": [
                    {
                        "type": "scrollable_page",
                        "name": "page",
                        "height": 100,
                        "subpage": "sub.json",
                        "children": [{ "type": "label", "text": "内联内容" }]
                    }
                ] }
            }"#,
            &[("sub.json", r#"{ "page": { "children": [] } }"#)],
        )
        .expect_err("children 与 subpage 同时出现");
        assert!(error.to_string().contains("不能同时"));
    }

    #[test]
    fn list_box_subpage_row_template_builds_rows() {
        let mut layout = AppLayout::parse_with_sources(
            r#"{
                "page": { "scroll": false, "children": [
                    {
                        "type": "list_box",
                        "name": "list",
                        "height": 120,
                        "items": [
                            { "title": "甲", "detail": "A" },
                            { "title": "乙", "detail": "B" }
                        ],
                        "subpage": "row.json"
                    }
                ] }
            }"#,
            &[(
                "row.json",
                r#"{
                    "page": {
                        "layout": { "direction": "row", "gap": 8, "padding": 4 },
                        "children": [
                            { "type": "label", "text": "{{title}}" },
                            { "type": "flex_spacer" },
                            { "type": "label", "text": "{{detail}}" }
                        ]
                    }
                }"#,
            )],
        )
        .expect("list_box 行模板");
        let document = build_document(&mut layout, 400.0, 300.0);
        let list = document
            .elements
            .iter()
            .find_map(|element| match element {
                cloud_ui_render::Element::ListBox(list) => Some(list),
                _ => None,
            })
            .expect("列表盒元素");
        let row_text = |needle: &str| {
            list.rows.iter().any(|row| {
                row.elements.iter().any(|element| {
                    matches!(
                        element,
                        cloud_ui_render::Element::Text { text, .. } if text == needle
                    )
                })
            })
        };
        assert!(row_text("甲"));
        assert!(row_text("乙"));
        assert!(row_text("A"));
        assert!(row_text("B"));
        assert!(
            document
                .regions
                .iter()
                .any(|region| region.name == "list#0")
        );
        assert!(
            document
                .regions
                .iter()
                .any(|region| region.name == "list#1")
        );
    }

    #[test]
    fn raising_a_panel_emits_layer_event() {
        let mut layout = AppLayout::parse_with_sources(
            r#"{
                "page": { "children": [
                    { "type": "active_panel", "name": "a", "src": "sub.json",
                      "x": 0, "y": 0, "width": 200, "height": 150 },
                    { "type": "active_panel", "name": "b", "src": "sub.json",
                      "x": 220, "y": 0, "width": 200, "height": 150 }
                ] }
            }"#,
            &[("sub.json", r#"{ "page": { "children": [] } }"#)],
        )
        .expect("两个面板");
        layout.start_panel_press(20.0, 10.0);
        assert!(matches!(
            layout.take_events().as_slice(),
            [LayoutEvent::ActivePanelLayerChanged { name }] if name == "a"
        ));
        assert_eq!(layout.state.panel_order, ["b", "a"]);
    }
}
