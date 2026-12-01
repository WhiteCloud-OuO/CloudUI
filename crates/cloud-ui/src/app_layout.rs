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
//! `flex_spacer` / `custom` / `spacer`，布局支持 `flex` 的横 / 纵方向、`gap` 与统一 `padding`。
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

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::path::Path;

use cloud_ui_core::{Edges, GridTrack, NodeId};
use serde_json::Value;

use crate::app::{AppEvent, Context, Decorations, WindowOptions};
use crate::view::{
    CalendarBox, CalendarDate, CalendarStyle, ComboBox, ComboBoxStyle, LabelStyle, ListBoxState,
    ListItem, ScrollablePageState, StackStyle, TableStyle, TextBlockStyle, TextEditStyle, Theme,
    View,
};

/// 布局文件最大字节数。
const MAX_LAYOUT_BYTES: u64 = 4 * 1024 * 1024;

/// 应用界面文件。
pub struct AppLayout {
    window: WindowSpec,
    page: Node,
    state: LayoutState,
    /// `custom` 节点名 → 后端注册的 Rust 构建器（画布 / 动态控件例外）。
    custom: HashMap<String, CustomBuilder>,
    /// 解析时收集的 `{{path}}` 绑定；`build` 前用它校验 data。
    bindings: Vec<Binding>,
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

    /// `combo_box` 选中项变化。
    ComboChanged { name: String, index: usize },

    /// `combo_box` 提交的新文字（选中项或可编辑输入）。
    ComboTextChanged { name: String, text: String },

    /// `calendar_box` 选中日期变化。
    CalendarChanged { name: String, date: CalendarDate },
}

/// 跨帧保存的控件状态；窗口句柄、滚动偏移、弹出窗都在这里。
#[derive(Default)]
struct LayoutState {
    lists: HashMap<String, ListBoxState>,
    pages: HashMap<String, ScrollablePageState>,
    combos: HashMap<String, ComboBox>,
    calendars: HashMap<String, CalendarBox>,
    /// 列表行的 `RegionClicked` 名字 → (列表名, 行下标)。
    actions: HashMap<String, (String, usize)>,
    events: Vec<LayoutEvent>,
}

/// 文件里的窗口属性。
#[derive(Debug, Clone)]
struct WindowSpec {
    title: String,
    size: (f32, f32),
    decorations: Decorations,
    title_bar: bool,
    caption_height: Option<f32>,
    corner_radius: f32,
}

/// 布局节点。
#[derive(Debug, Clone)]
enum Node {
    Stack {
        direction: Direction,
        gap: f32,
        padding: Edges,
        children: Vec<Node>,
    },
    Panel {
        padding: Option<f32>,
        children: Vec<Node>,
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
        numeric_mode: bool,
    },
    TextBox {
        name: String,
        text: String,
        height: f32,
        auto_wrap: Option<BoolSpec>,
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
    },
    ScrollablePage {
        name: String,
        height: NumberSpec,
        padding: Option<f32>,
        gap: Option<f32>,
        client_gap: Option<f32>,
        scrollbar: Option<bool>,
        children: Vec<Node>,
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
    Table(TableSpec),
    Spacer {
        width: f32,
        height: f32,
    },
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

impl AppLayout {
    /// 读一份 JSON 布局文件。
    pub fn load(path: impl AsRef<Path>) -> Result<Self, LayoutError> {
        let path = path.as_ref();
        let metadata = std::fs::metadata(path).map_err(|error| {
            LayoutError::new(format!("读不了布局文件 {}：{error}", path.display()))
        })?;
        if metadata.len() > MAX_LAYOUT_BYTES {
            return Err(LayoutError::new(format!(
                "布局文件 {} 太大（{} 字节，上限 {MAX_LAYOUT_BYTES}）",
                path.display(),
                metadata.len()
            )));
        }
        let text = std::fs::read_to_string(path).map_err(|error| {
            LayoutError::new(format!("读不了布局文件 {}：{error}", path.display()))
        })?;
        Self::parse(&text).map_err(|error| {
            LayoutError::new(format!("布局文件 {}：{}", path.display(), error.message))
        })
    }

    /// 从 JSON 文本解析。
    pub fn parse(text: &str) -> Result<Self, LayoutError> {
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
        let page = parse_node(page)?;
        validate_unique_names(&page)?;
        let mut state = LayoutState::default();
        collect_state(&page, &mut state);
        let mut bindings = Vec::new();
        collect_bindings(&page, &mut bindings);
        Ok(Self {
            window,
            page,
            state,
            custom: HashMap::new(),
            bindings,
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
        self.custom.insert(name.into(), Box::new(builder));
    }

    /// 文件里的窗口属性，转成 [`WindowOptions`]。
    pub fn window(&self) -> WindowOptions {
        let mut options = WindowOptions {
            title: self.window.title.clone(),
            size: self.window.size,
            decorations: self.window.decorations,
            caption_height: self.window.caption_height,
            corner_radius: self.window.corner_radius,
            ..Default::default()
        };
        if self.window.decorations == Decorations::None
            && self.window.title_bar
            && options.caption_height.is_none()
        {
            options.caption_height = Some(36.0);
        }
        options
    }

    /// 每帧调用一次：同步弹出窗、处理本帧全部事件、返回布局控件事件。
    ///
    /// 普通应用用这个入口即可；`sync` / `handle` / `take_events` 留给需要自己拆分流程的场景。
    #[must_use]
    pub fn update(&mut self, ctx: &Context) -> Vec<LayoutEvent> {
        self.sync(ctx);
        for event in ctx.events() {
            self.handle(ctx, event);
        }
        self.take_events()
    }

    /// 每帧在 `Application::update` 里、处理事件前调用：推进下拉框 / 日历的弹出窗状态。
    pub fn sync(&mut self, ctx: &Context) {
        for combo in self.state.combos.values_mut() {
            combo.sync(ctx);
        }
        for calendar in self.state.calendars.values_mut() {
            calendar.sync();
        }
    }

    /// 把这一帧的应用事件转给布局里的复合控件，并收集界面事件。
    ///
    /// 通常由 [`AppLayout::update`] 调用；只有自己拆分同步 / 事件流程时才直接调它。
    pub fn handle(&mut self, ctx: &Context, event: &AppEvent) {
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

        let LayoutState {
            combos,
            calendars,
            actions,
            lists,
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
        std::mem::take(&mut self.state.events)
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
    }

    /// `list_box` 当前选中行；控件还没建出来时为 `None`。
    pub fn list_selected(&self, name: &str) -> Option<usize> {
        self.state.lists.get(name).and_then(|list| list.selected)
    }

    /// `combo_box` 当前选中项；控件还没建出来时为 `None`。
    pub fn combo_selected(&self, name: &str) -> Option<usize> {
        self.state.combos.get(name).and_then(ComboBox::selected)
    }

    /// `combo_box` 按钮当前显示的文字。
    pub fn combo_text(&self, name: &str) -> Option<&str> {
        self.state.combos.get(name).map(ComboBox::selected_text)
    }

    /// `calendar_box` 当前选中日期；控件还没建出来时为 `None`。
    pub fn calendar_selected(&self, name: &str) -> Option<CalendarDate> {
        self.state
            .calendars
            .get(name)
            .and_then(CalendarBox::selected)
    }

    /// 设置 `list_box` 选中行；找不到控件时返回 `false`。
    pub fn set_list_selected(&mut self, name: &str, index: Option<usize>) -> bool {
        let Some(list) = self.state.lists.get_mut(name) else {
            return false;
        };
        list.selected = index;
        true
    }

    /// 设置 `combo_box` 选中项；控件还没建出来时返回 `false`。
    pub fn set_combo_selected(&mut self, name: &str, index: Option<usize>) -> bool {
        let Some(combo) = self.state.combos.get_mut(name) else {
            return false;
        };
        combo.set_selected(index);
        true
    }

    /// 设置 `calendar_box` 选中日期；控件还没建出来时返回 `false`。
    pub fn set_calendar_selected(&mut self, name: &str, date: Option<CalendarDate>) -> bool {
        let Some(calendar) = self.state.calendars.get_mut(name) else {
            return false;
        };
        calendar.set_selected(date);
        true
    }

    /// `calendar_box` 当前是否处于月份模式；控件还没建出来时为 `None`。
    pub fn calendar_month_mode(&self, name: &str) -> Option<bool> {
        self.state.calendars.get(name).map(CalendarBox::month_mode)
    }

    /// 设置 `calendar_box` 的月份模式；控件还没建出来时返回 `false`。
    pub fn set_calendar_month_mode(&mut self, name: &str, month_mode: bool) -> bool {
        let Some(calendar) = self.state.calendars.get_mut(name) else {
            return false;
        };
        calendar.set_month_mode(month_mode);
        true
    }

    /// 把 JSON 界面展开到这一帧的 [`View`]。
    ///
    /// `data` 是 `{{...}}` 数据绑定的来源；`maximized` 只影响根背景圆角与标题栏按钮。
    /// `list_box`、`scrollable_page`、ComboBox、CalendarBox 的跨帧状态保存在 `AppLayout` 里。
    /// 绑定校验失败时 debug 构建会断言，release 只记录 `tracing::error!`。
    pub fn build(&mut self, view: &mut View, theme: &Theme, data: &Value, maximized: bool) {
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
        view.background_rounded(theme.background, radius);
        if self.window.decorations == Decorations::None && self.window.title_bar {
            view.title_bar(&self.window.title, theme.title_bar(), maximized);
        }
        build_node(view, theme, data, &self.page, &mut self.state, &self.custom);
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
    }
}

fn build_node(
    view: &mut View,
    theme: &Theme,
    data: &Value,
    node: &Node,
    state: &mut LayoutState,
    custom: &HashMap<String, CustomBuilder>,
) {
    match node {
        Node::Stack {
            direction,
            gap,
            padding,
            children,
        } => {
            let style = StackStyle {
                gap: *gap,
                padding: *padding,
            };
            let add = |ui: &mut View| {
                for child in children {
                    build_node(ui, theme, data, child, state, custom);
                }
            };
            match direction {
                Direction::Row => {
                    view.row(style, add);
                }
                Direction::Column => {
                    view.column(style, add);
                }
            }
        }
        Node::Panel { padding, children } => {
            let mut style = theme.panel();
            if let Some(padding) = padding {
                style.padding = Edges::all(*padding);
            }
            view.panel(style, |ui| {
                for child in children {
                    build_node(ui, theme, data, child, state, custom);
                }
            });
        }
        Node::Text { text, style } => {
            view.label(resolve(text, data), label_style(theme, *style));
        }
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
            );
        }
        Node::Button { name, text } => {
            view.button(name, resolve(text, data), theme.button());
        }
        Node::TextEdit {
            name,
            text,
            numeric_mode,
        } => {
            view.text_edit(
                name,
                resolve(text, data),
                TextEditStyle {
                    numeric_mode: *numeric_mode,
                    ..theme.text_edit()
                },
            );
        }
        Node::TextBox {
            name,
            text,
            height,
            auto_wrap,
        } => {
            let mut style = theme.text_box(*height);
            if let Some(auto_wrap) = auto_wrap {
                style.auto_line_wrap = auto_wrap.resolve(data);
            }
            view.text_box(name, resolve(text, data), style);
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
            view.radio_button(name, style);
        }
        Node::CheckBox {
            name,
            value,
            enabled,
        } => {
            let mut style = theme.check_box();
            style.value = value.resolve(data);
            style.enabled = *enabled;
            view.check_box(name, style);
        }
        Node::Switch {
            name,
            value,
            enabled,
        } => {
            let mut style = theme.switch();
            style.value = value.resolve(data);
            style.enabled = *enabled;
            view.switch(name, style);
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
            view.numeric_slide_rail(name, style);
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
            view.drop_down_button(name, style);
        }
        Node::FlexSpacer => {
            view.flex_spacer();
        }
        Node::Custom { name } => {
            if let Some(builder) = custom.get(name) {
                builder(view, theme, data, name);
            } else {
                tracing::warn!(name, "custom 节点没有注册 Rust 构建器，跳过");
            }
        }
        Node::ListBox {
            name,
            height,
            items,
            ..
        } => {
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
            let list_state = state.lists.entry(name.clone()).or_default().clone();
            view.list_box(name, &items, theme.list_box(*height), list_state);
        }
        Node::ScrollablePage {
            name,
            height,
            padding,
            gap,
            client_gap,
            scrollbar,
            children,
        } => {
            let mut style = theme.scrollable_page(height.resolve(data).unwrap_or(200.0).max(1.0));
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
                    build_node(ui, theme, data, child, state, custom);
                }
            });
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
            combo.view(view);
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
            calendar.view(view);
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
        }
        Node::Spacer { width, height } => {
            view.spacer(*width, *height);
        }
    }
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

fn collect_state(node: &Node, state: &mut LayoutState) {
    match node {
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

fn collect_bindings(node: &Node, bindings: &mut Vec<Binding>) {
    match node {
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
            height,
            children,
            ..
        } => {
            collect_number_binding(height, format!("scrollable_page {name}.height"), bindings);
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
        Node::Custom { .. } | Node::FlexSpacer | Node::Spacer { .. } => {}
    }
}

fn validate_unique_names(node: &Node) -> Result<(), LayoutError> {
    fn walk(
        node: &Node,
        names: &mut HashSet<String>,
        radios: &mut HashMap<(String, u64), String>,
    ) -> Result<(), LayoutError> {
        let name = match node {
            Node::ListBox { name, .. }
            | Node::ScrollablePage { name, .. }
            | Node::ComboBox { name, .. }
            | Node::CalendarBox { name, .. }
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
        } = node
            && let Some(previous) = radios.insert((group.clone(), *index), name.clone())
        {
            return Err(LayoutError::new(format!(
                "单选按钮 {name} 与 {previous} 的 group `{group}` / index {index} 重复"
            )));
        }
        match node {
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
        decorations: Decorations::System,
        title_bar: false,
        caption_height: None,
        corner_radius: 12.0,
    }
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
            "decorations",
            "title_bar",
            "caption_height",
            "corner_radius",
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
    let decorations = match object.get("decorations").and_then(Value::as_str) {
        None | Some("system") => Decorations::System,
        Some("none") => Decorations::None,
        Some(other) => {
            return Err(LayoutError::new(format!(
                "window.decorations 只支持 \"none\" / \"system\"，读到 {other}"
            )));
        }
    };
    let title_bar = object
        .get("title_bar")
        .and_then(Value::as_bool)
        .unwrap_or(decorations == Decorations::None);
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
        decorations,
        title_bar,
        caption_height,
        corner_radius,
    })
}

fn parse_node(value: &Value) -> Result<Node, LayoutError> {
    let object = value
        .as_object()
        .ok_or_else(|| LayoutError::new("节点必须是对象"))?;
    let kind = object.get("type").and_then(Value::as_str).unwrap_or("stem");
    let allowed: Option<&[&str]> = match kind {
        "page" | "stem" => Some(&["type", "layout", "padding", "children"]),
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
        "text_edit" => Some(&["type", "name", "text", "numeric_mode"]),
        "text_box" => Some(&["type", "name", "text", "height", "auto_wrap"]),
        "list_box" => Some(&["type", "name", "height", "items", "selected"]),
        "scrollable_page" => Some(&[
            "type",
            "name",
            "height",
            "padding",
            "gap",
            "client_gap",
            "scrollbar",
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
        "drop_down_button" | "dropdown_button" => {
            Some(&["type", "name", "text", "width", "editable", "expanded"])
        }
        "flex_spacer" => Some(&["type"]),
        "custom" => Some(&["type", "name"]),
        "spacer" => Some(&["type", "width", "height"]),
        _ => None,
    };
    if let Some(allowed) = allowed {
        allow_fields(object, kind, allowed)?;
    }
    match kind {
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
            let numeric_mode = object
                .get("numeric_mode")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            Ok(Node::TextEdit {
                name,
                text,
                numeric_mode,
            })
        }
        "text_box" => {
            let name = required_name(object)?;
            let text = object
                .get("text")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            let height = object
                .get("height")
                .map(|value| number(value, "text_box.height"))
                .transpose()?
                .unwrap_or(80.0);
            let auto_wrap = object
                .get("auto_wrap")
                .map(|value| parse_bool_spec(value, "text_box.auto_wrap"))
                .transpose()?;
            Ok(Node::TextBox {
                name,
                text,
                height,
                auto_wrap,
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
        "table" => parse_table(object),
        "radio_button" | "radio" => parse_radio_button(object),
        "check_box" | "checkbox" => parse_check_box(object),
        "switch" => parse_switch(object),
        "numeric_slide_rail" | "slide_rail" => parse_slide_rail(object),
        "drop_down_button" | "dropdown_button" => parse_drop_down_button(object),
        "flex_spacer" => Ok(Node::FlexSpacer),
        "custom" => {
            let name = required_name(object)?;
            Ok(Node::Custom { name })
        }
        "spacer" => {
            let width = object
                .get("width")
                .map(|value| number(value, "spacer.width"))
                .transpose()?
                .unwrap_or(0.0);
            let height = object
                .get("height")
                .map(|value| number(value, "spacer.height"))
                .transpose()?
                .unwrap_or(0.0);
            Ok(Node::Spacer { width, height })
        }
        other => Err(LayoutError::new(format!(
            "不支持的节点类型 {other}（支持 page / stem / panel / text / label / text_block / text_button / button / text_edit / text_box / radio_button / check_box / switch / numeric_slide_rail / drop_down_button / list_box / scrollable_page / combo_box / calendar_box / table / flex_spacer / custom / spacer）"
        ))),
    }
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
    Ok(Node::ListBox {
        name,
        height,
        items: parsed,
        selected,
    })
}

fn parse_scrollable_page(object: &serde_json::Map<String, Value>) -> Result<Node, LayoutError> {
    let name = required_name(object)?;
    let height = match object.get("height") {
        None => NumberSpec::Fixed(200.0),
        Some(value) => parse_number_spec(value, "scrollable_page.height")?,
    };
    let padding = optional_number(object, "padding")?;
    let gap = optional_number(object, "gap")?;
    let client_gap = optional_number(object, "client_gap")?;
    let scrollbar = object.get("scrollbar").and_then(Value::as_bool);
    let children = parse_children(object)?;
    Ok(Node::ScrollablePage {
        name,
        height,
        padding,
        gap,
        client_gap,
        scrollbar,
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
    let layout = match object.get("layout") {
        None => None,
        Some(Value::Object(layout)) => Some(layout),
        Some(_) => return Err(LayoutError::new("layout 必须是对象")),
    };
    if let Some(layout) = layout {
        allow_fields(layout, "layout", &["direction", "gap", "padding"])?;
    }
    let direction = match layout
        .and_then(|layout| layout.get("direction"))
        .and_then(Value::as_str)
    {
        None | Some("column") => Direction::Column,
        Some("row") => Direction::Row,
        Some(other) => {
            return Err(LayoutError::new(format!(
                "layout.direction 只支持 row / column，读到 {other}"
            )));
        }
    };
    let gap = layout
        .and_then(|layout| layout.get("gap"))
        .map(|value| number(value, "layout.gap"))
        .transpose()?
        .unwrap_or(0.0);
    let padding = parse_padding(object, layout)?;
    let children = parse_children(object)?;
    Ok(Node::Stack {
        direction,
        gap,
        padding,
        children,
    })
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

fn parse_children(object: &serde_json::Map<String, Value>) -> Result<Vec<Node>, LayoutError> {
    let children = object
        .get("children")
        .and_then(Value::as_array)
        .ok_or_else(|| LayoutError::new("节点缺 children 数组"))?;
    children.iter().map(parse_node).collect()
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
                "window": { "title": "T", "size": [320, 200], "decorations": "none" },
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
                        { "type": "text_edit", "name": "num", "text": "42", "numeric_mode": true }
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
        assert!(document.elements.iter().any(|element| matches!(
            element,
            cloud_ui_render::Element::ListBox(list) if list.region_name == "recent"
        )));
        let metrics = view
            .scrollable_page_metrics("page")
            .expect("可滚动页面应记录 metrics");
        assert!(metrics.viewport_height > 0.0);
        assert_eq!(layout.list_selected("recent"), Some(0));
        assert_eq!(layout.combo_selected("combo"), Some(1));
        assert_eq!(layout.combo_text("combo"), Some("二"));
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
        assert!(document.elements.iter().any(|element| matches!(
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
        let Node::Stack { children, .. } = &layout.page else {
            panic!("根应是 stack");
        };
        let Node::CalendarBox {
            month_mode: plain, ..
        } = &children[0]
        else {
            panic!("第一个节点应是 calendar_box");
        };
        let Node::CalendarBox {
            month_mode: months, ..
        } = &children[1]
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
        let Node::Stack { children, .. } = &layout.page else {
            panic!("根应是 stack");
        };
        let Node::Table(table) = &children[0] else {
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
}
