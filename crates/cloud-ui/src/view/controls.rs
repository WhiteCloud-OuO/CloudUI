//! 单选按钮、复选框、开关、数值滑轨与下拉式按钮。
//!
//! 这些控件都有物理像素尺寸（边框 1px、直径 18px 之类）与一层短动画，所以和基础控件分开：
//! `View` 只负责布局尺寸与控件树，绘制参数、命中区域与动画状态都收在这一模块里。

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::thread::LocalKey;
use std::time::{Duration, Instant};

use cloud_ui_core::{Node, NodeKind, Rect, SizeSpec};
use cloud_ui_render::{Color, Element, FontSlot, HitShape, PathCommand, Region};

use super::{TextEditStyle, View, Widget};

/// 单选按钮样式：一个圆形的可点击控件。
///
/// 同一个 `group` 里最多只有一个 `value == true`（由应用在收到
/// [`AppEvent::RadioButtonChanged`](crate::AppEvent::RadioButtonChanged) 后把同组其他按钮置 false）。
#[derive(Debug, Clone)]
pub struct RadioButtonStyle {
    /// 分组名；同一组里互斥。
    pub group: String,

    /// 序号：同一个 `group` 里必须唯一；`View::radio_group_get_value` 返回选中的那个。
    pub index: u64,

    /// 当前是否选中；`true` 时画内部填充圆。
    pub value: bool,

    /// 是否可交互；`false` 时不响应点击，外观转灰。
    pub enabled: bool,

    /// 边框与填充色。
    pub fore_color: Color,

    /// 圆形区域的底色。
    pub back_color: Color,

    /// 圆形边框的直径（物理像素），缺省 18。
    pub diameter: f32,
}

impl Default for RadioButtonStyle {
    fn default() -> Self {
        Self {
            group: String::new(),
            index: 0,
            value: false,
            enabled: true,
            fore_color: Color::rgb(48, 108, 220),
            back_color: Color::rgb(32, 32, 40),
            diameter: 18.0,
        }
    }
}

/// 复选框样式：一个连续曲率圆角矩形的可点击控件。
///
/// 边框、圆角半径、对勾线宽都按**物理像素**解释，`View::set_dpi` 负责换算成点。
#[derive(Debug, Clone)]
pub struct CheckBoxStyle {
    /// 当前是否选中；`true` 时画填充与对勾，`false` 时只留边框。
    pub value: bool,

    /// 是否可交互；`false` 时不响应点击，外观转灰。
    pub enabled: bool,

    /// 边框与填充色。
    pub fore_color: Color,

    /// 未选中时内部空白区域的颜色。
    pub back_color: Color,

    /// 内部两条直线的颜色。
    pub line_color: Color,

    /// 对勾线宽（物理像素），缺省 1。
    pub check_thickness: f32,

    /// 边框边长（物理像素），缺省 18。
    pub size: f32,

    /// 圆角半径（物理像素），缺省 8；采用连续曲率的超椭圆圆角。
    pub radius: f32,
}

impl Default for CheckBoxStyle {
    fn default() -> Self {
        Self {
            value: false,
            enabled: true,
            fore_color: Color::rgb(48, 108, 220),
            back_color: Color::rgb(32, 32, 40),
            line_color: Color::rgb(255, 255, 255),
            check_thickness: 1.0,
            size: 18.0,
            radius: 8.0,
        }
    }
}

/// 开关样式：胶囊型轨道 + 圆形滑块。
///
/// 宽高、边框、滑块内边距都按**物理像素**解释，`View::set_dpi` 负责换算成点。
#[derive(Debug, Clone)]
pub struct SwitchStyle {
    /// 当前是否打开；`true` 时轨道填充可见、滑块在右侧。
    pub value: bool,

    /// 是否可交互；`false` 时不响应点击，外观转灰。
    pub enabled: bool,

    /// 胶囊边框颜色。
    pub border_color: Color,

    /// 背景颜色：关闭时胶囊内部的空白处颜色。
    pub back_color: Color,

    /// 填充颜色：打开时胶囊内部的颜色；缺省与 `border_color` 一致。
    pub fill_color: Color,

    /// 打开时圆形滑块的颜色；缺省与 `back_color` 一致。
    pub on_slider_color: Color,

    /// 关闭时圆形滑块的颜色；缺省与 `border_color` 一致。
    pub off_slider_color: Color,

    /// 轨道宽度（物理像素），缺省 45。
    pub width: f32,

    /// 轨道高度（物理像素），缺省 18。
    pub height: f32,
}

impl SwitchStyle {
    /// 用边框色和背景色造一份样式，填充 / 两种滑块色按缺省规则跟随。
    pub fn new(border_color: Color, back_color: Color) -> Self {
        let mut style = Self {
            value: false,
            enabled: true,
            border_color,
            back_color,
            fill_color: border_color,
            on_slider_color: back_color,
            off_slider_color: border_color,
            width: 45.0,
            height: 18.0,
        };
        style.sync_colors();
        style
    }

    /// 把填充色 / 两种滑块色重新同步到边框色和背景色的缺省关系：
    /// 填充 = 边框，打开滑块 = 背景，关闭滑块 = 边框。
    pub fn sync_colors(&mut self) {
        self.fill_color = self.border_color;
        self.on_slider_color = self.back_color;
        self.off_slider_color = self.border_color;
    }
}

impl Default for SwitchStyle {
    fn default() -> Self {
        Self::new(Color::rgb(48, 108, 220), Color::rgb(32, 32, 40))
    }
}

/// 开关滑块直径比轨道高度小的物理像素数。
const SWITCH_THUMB_GAP: f32 = 6.0;

/// 数值滑轨的轨道高度（物理像素）。
const SLIDE_RAIL_TRACK_HEIGHT: f32 = 6.0;

/// 数值滑轨的滑块直径（物理像素）。
const SLIDE_RAIL_THUMB_SIZE: f32 = 18.0;

/// 禁用态数值滑轨的圆形滑块颜色（0xff888888）。
const DISABLED_SLIDE_RAIL_THUMB: Color = Color::rgb(0x88, 0x88, 0x88);

/// 数值滑轨样式：底层胶囊滑槽 + 顶层圆形滑块。
///
/// 宽度、滑槽高度、滑块尺寸都按**物理像素**解释，`View::set_dpi` 负责换算成点。
#[derive(Debug, Clone)]
pub struct NumericSlideRailStyle {
    /// 当前值，夹在 `minimum..=maximum` 之间。
    pub value: i64,

    /// 最小值。
    pub minimum: i64,

    /// 最大值。
    pub maximum: i64,

    /// 是否可交互；`false` 时不响应拖动，外观转灰。
    pub enabled: bool,

    /// 滑槽宽度（物理像素），缺省 120。
    pub width: f32,

    /// 滑槽颜色。
    pub sliding_slot_color: Color,

    /// 滑块颜色。
    pub slider_color: Color,
}

impl Default for NumericSlideRailStyle {
    fn default() -> Self {
        Self {
            value: 0,
            minimum: 0,
            maximum: 100,
            enabled: true,
            width: 120.0,
            sliding_slot_color: Color::rgb(58, 58, 70),
            slider_color: Color::rgb(48, 108, 220),
        }
    }
}

/// 下拉式按钮的左右文字内边距（物理像素）。
const DROP_DOWN_TEXT_PADDING: f32 = 12.0;

/// 下拉式按钮箭头距右边缘的留白（物理像素）。
const DROP_DOWN_CHEVRON_RIGHT_PADDING: f32 = 12.0;

/// 下拉式按钮箭头单条直线的长度（物理像素）。
const DROP_DOWN_CHEVRON_LENGTH: f32 = 7.5;

/// 下拉式按钮箭头与文字之间的留白（物理像素）。
const DROP_DOWN_CHEVRON_GAP: f32 = 8.0;

/// 下拉式按钮样式：圆角矩形 + 标签 / windowless edit + 右侧箭头。
#[derive(Debug, Clone)]
pub struct DropDownButtonStyle {
    /// 文本内容；label 与 windowless edit 共用。
    pub text: String,

    /// `true` 显示 windowless edit，`false` 显示标签。
    pub editable: bool,

    /// 箭头方向：`true` 为向上（／＼），`false` 为向下（＼／）。
    pub expanded: bool,

    /// 控件宽度（物理像素），缺省 220。
    pub width: f32,

    /// 控件高度（物理像素），缺省 32。
    pub height: f32,

    /// 圆角半径（物理像素），缺省 8。
    pub radius: f32,

    /// 圆角矩形底色。
    pub background: Color,

    /// 文本颜色。
    pub text_color: Color,

    /// 箭头颜色。
    pub chevron_color: Color,

    /// 字号（点）。
    pub size: f32,
}

impl Default for DropDownButtonStyle {
    fn default() -> Self {
        Self {
            text: String::new(),
            editable: false,
            expanded: false,
            width: 220.0,
            height: 32.0,
            radius: 8.0,
            background: Color::rgb(40, 40, 50),
            text_color: Color::rgb(236, 236, 242),
            chevron_color: Color::rgb(150, 150, 162),
            size: 14.0,
        }
    }
}

/// 连续曲率圆角的超椭圆指数：大于 2 时圆角在切点处曲率为 0，与直边平滑相接。
const SQUIRCLE_EXPONENT: f32 = 4.0;

/// 每个圆角采样的段数；18 物理像素下每段不到半个像素。
const SQUIRCLE_SEGMENTS: usize = 12;

/// 填充类动画（单选按钮的填充圆、复选框的填充块）的时长。
const FILL_ANIMATION: Duration = Duration::from_millis(80);

/// 开关填充 / 滑块动画的时长。
const SWITCH_ANIMATION: Duration = Duration::from_millis(240);

/// 一个填充动画：`from` → `to`，0 = 空、1 = 满。
struct FillAnimation {
    value: bool,
    from: f32,
    to: f32,
    started: Instant,
    running: bool,
}

/// 开关动画：填充进度线性变化，滑块位置用 ease-out 产生阻尼感。
struct SwitchAnimation {
    value: bool,
    progress: f32,
    position: f32,
    from_progress: f32,
    to_progress: f32,
    from_position: f32,
    to_position: f32,
    started: Instant,
    running: bool,
}

thread_local! {
    static RADIO_ANIMATIONS: RefCell<HashMap<String, FillAnimation>> = RefCell::new(HashMap::new());
    static CHECK_ANIMATIONS: RefCell<HashMap<String, FillAnimation>> = RefCell::new(HashMap::new());
    static SWITCH_ANIMATIONS: RefCell<HashMap<String, SwitchAnimation>> = RefCell::new(HashMap::new());
    static FILL_ANIMATING: Cell<bool> = const { Cell::new(false) };
}

/// 开始一帧时清掉动画标记；`View::new` 调它。
pub(super) fn reset_animating() {
    FILL_ANIMATING.with(|flag| flag.set(false));
}

/// 这一帧是否还有动画在跑；`View::build` 写进 `Document.animating`。
pub(super) fn animating() -> bool {
    FILL_ANIMATING.with(Cell::get)
}

/// 算这个 radio 这一帧的填充进度（0–1），并推进 / 结束动画。
fn radio_progress(name: &str, value: bool) -> f32 {
    fill_progress(&RADIO_ANIMATIONS, name, value)
}

/// 算这个复选框这一帧的填充进度（0–1），并推进 / 结束动画。
fn check_progress(name: &str, value: bool) -> f32 {
    fill_progress(&CHECK_ANIMATIONS, name, value)
}

fn fill_progress(
    map: &'static LocalKey<RefCell<HashMap<String, FillAnimation>>>,
    name: &str,
    value: bool,
) -> f32 {
    map.with(|animations| {
        let mut animations = animations.borrow_mut();
        let now = Instant::now();
        let animation = animations
            .entry(name.to_owned())
            .or_insert_with(|| FillAnimation {
                value,
                from: if value { 1.0 } else { 0.0 },
                to: if value { 1.0 } else { 0.0 },
                started: now,
                running: false,
            });
        if animation.value != value {
            animation.value = value;
            animation.from = fill_current(animation, now);
            animation.to = if value { 1.0 } else { 0.0 };
            animation.started = now;
            animation.running = true;
        }
        let progress = fill_current(animation, now);
        if animation.running {
            if progress == animation.to {
                animation.running = false;
            } else {
                FILL_ANIMATING.with(|flag| flag.set(true));
            }
        }
        progress
    })
}

fn fill_current(animation: &FillAnimation, now: Instant) -> f32 {
    if !animation.running {
        return animation.to;
    }
    let elapsed = now.duration_since(animation.started).as_secs_f32();
    let t = (elapsed / FILL_ANIMATION.as_secs_f32()).min(1.0);
    if t >= 1.0 {
        return animation.to;
    }
    animation.from + (animation.to - animation.from) * t
}

/// 算这个开关这一帧的填充进度和滑块位置（都是 0–1），并推进 / 结束动画。
///
/// 填充进度线性变化；滑块位置走 ease-out，两个方向都从初速逐渐减速到 0。
fn switch_progress(name: &str, value: bool) -> (f32, f32) {
    SWITCH_ANIMATIONS.with(|animations| {
        let mut animations = animations.borrow_mut();
        let now = Instant::now();
        let target = if value { 1.0 } else { 0.0 };
        let animation = animations
            .entry(name.to_owned())
            .or_insert_with(|| SwitchAnimation {
                value,
                progress: target,
                position: target,
                from_progress: target,
                to_progress: target,
                from_position: target,
                to_position: target,
                started: now,
                running: false,
            });
        if animation.value != value {
            animation.value = value;
            animation.from_progress = animation.progress;
            animation.from_position = animation.position;
            animation.to_progress = target;
            animation.to_position = target;
            animation.started = now;
            animation.running = true;
        }
        if animation.running {
            let elapsed = now.duration_since(animation.started).as_secs_f32();
            let t = (elapsed / SWITCH_ANIMATION.as_secs_f32()).min(1.0);
            if t >= 1.0 {
                animation.progress = animation.to_progress;
                animation.position = animation.to_position;
                animation.running = false;
            } else {
                animation.progress =
                    animation.from_progress + (animation.to_progress - animation.from_progress) * t;
                animation.position = animation.from_position
                    + (animation.to_position - animation.from_position) * ease_out(t);
                FILL_ANIMATING.with(|flag| flag.set(true));
            }
        }
        (animation.progress, animation.position)
    })
}

/// 三次 ease-out：t=0 时速度最大，t=1 时速度为 0。
fn ease_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

impl View {
    /// 设置窗口 DPI（96 = 100%）。控件的物理像素尺寸按它换算成点。
    ///
    /// 不设置时按系统 DPI。
    pub fn set_dpi(&mut self, dpi: u32) {
        self.scale = (dpi.max(48) as f32) / 96.0;
    }

    /// 一个单选按钮；`name` 会出现在 `AppEvent::RegionClicked` /
    /// [`AppEvent::RadioButtonChanged`](crate::AppEvent::RadioButtonChanged) 里。
    pub fn radio_button(
        &mut self,
        name: impl Into<String>,
        style: RadioButtonStyle,
    ) -> cloud_ui_core::NodeId {
        let name = name.into();
        let group = style.group.clone();
        if let Some(entries) = self.radio_groups.get(&group) {
            assert!(
                !entries.iter().any(|(index, _, _)| *index == style.index),
                "单选按钮 group `{group}` 里 index `{}` 重复",
                style.index
            );
        }
        let index = style.index;
        let value = style.value;
        let progress = radio_progress(&name, value);
        let mut node = Node::new(NodeKind::Control);
        let size = style.diameter / self.scale;
        node.width = SizeSpec::Fixed(size);
        node.height = SizeSpec::Fixed(size);
        let id = self.push(
            node,
            Widget::RadioButton {
                name,
                style,
                progress,
            },
        );
        self.radio_groups
            .entry(group)
            .or_default()
            .push((index, value, id));
        id
    }

    /// 把这个 group 里 `index` 的按钮设为 `true`，同组其他按钮设为 `false`。
    ///
    /// 状态有变化时更新填充圆动画（80ms）；找不到 group / index 返回 `false`。
    pub fn radio_group_set_value(&mut self, group: &str, index: u64) -> bool {
        let Some(entries) = self.radio_groups.get(group).cloned() else {
            return false;
        };
        if !entries.iter().any(|(existing, _, _)| *existing == index) {
            return false;
        }
        for (existing, _, _) in entries {
            self.set_radio_value(group, existing, existing == index);
        }
        true
    }

    fn set_radio_value(&mut self, group: &str, index: u64, value: bool) {
        let Some(entries) = self.radio_groups.get_mut(group) else {
            return;
        };
        let Some((_, current, node)) = entries
            .iter_mut()
            .find(|(existing, _, _)| *existing == index)
        else {
            return;
        };
        if *current == value {
            return;
        }
        *current = value;
        let node = *node;
        let Some(Widget::RadioButton {
            name,
            style,
            progress,
        }) = self.widgets.get_mut(&node)
        else {
            return;
        };
        style.value = value;
        *progress = radio_progress(name, value);
    }

    /// 这个 group 里 `value == true` 的单选按钮序号；全为 false 返回 -1。
    ///
    /// 要在这一组的按钮都加进 `View` 之后调用（构建顺序靠前的按钮看不到后面还没加的）。
    pub fn radio_group_get_value(&self, group: &str) -> i64 {
        self.radio_groups
            .get(group)
            .and_then(|entries| {
                entries
                    .iter()
                    .find(|(_, value, _)| *value)
                    .map(|(index, _, _)| *index as i64)
            })
            .unwrap_or(-1)
    }

    /// 一个复选框；`name` 会出现在 `AppEvent::RegionClicked` /
    /// [`AppEvent::CheckBoxChanged`](crate::AppEvent::CheckBoxChanged) 里。
    pub fn check_box(
        &mut self,
        name: impl Into<String>,
        style: CheckBoxStyle,
    ) -> cloud_ui_core::NodeId {
        let name = name.into();
        let progress = check_progress(&name, style.value);
        let mut node = Node::new(NodeKind::Control);
        let size = style.size / self.scale;
        node.width = SizeSpec::Fixed(size);
        node.height = SizeSpec::Fixed(size);
        self.push(
            node,
            Widget::CheckBox {
                name,
                style,
                progress,
            },
        )
    }

    /// 一个开关；`name` 会出现在 `AppEvent::RegionClicked` /
    /// [`AppEvent::SwitchChanged`](crate::AppEvent::SwitchChanged) 里。
    pub fn switch(&mut self, name: impl Into<String>, style: SwitchStyle) -> cloud_ui_core::NodeId {
        let name = name.into();
        let (progress, position) = switch_progress(&name, style.value);
        let mut node = Node::new(NodeKind::Control);
        node.width = SizeSpec::Fixed(style.width / self.scale);
        node.height = SizeSpec::Fixed(style.height / self.scale);
        self.push(
            node,
            Widget::Switch {
                name,
                style,
                progress,
                position,
            },
        )
    }

    /// 一个数值滑轨；只有圆形滑块写命中区域，拖动时派
    /// [`AppEvent::SlideRailChanged`](crate::AppEvent::SlideRailChanged)。
    pub fn numeric_slide_rail(
        &mut self,
        name: impl Into<String>,
        style: NumericSlideRailStyle,
    ) -> cloud_ui_core::NodeId {
        let mut node = Node::new(NodeKind::Control);
        node.width = SizeSpec::Fixed(style.width / self.scale);
        node.height = SizeSpec::Fixed(SLIDE_RAIL_THUMB_SIZE / self.scale);
        self.push(
            node,
            Widget::NumericSlideRail {
                name: name.into(),
                style,
            },
        )
    }

    /// 一个下拉式按钮；点击 windowless edit 之外的区域切换展开状态。
    pub fn drop_down_button(
        &mut self,
        name: impl Into<String>,
        style: DropDownButtonStyle,
    ) -> cloud_ui_core::NodeId {
        let mut node = Node::new(NodeKind::Control);
        node.width = SizeSpec::Fixed(style.width / self.scale);
        node.height = SizeSpec::Fixed(style.height / self.scale);
        self.push(
            node,
            Widget::DropDownButton {
                name: name.into(),
                style,
            },
        )
    }
}

/// 系统 DPI 缩放；非 Windows 固定 1.0。
fn system_scale() -> f32 {
    #[cfg(windows)]
    {
        unsafe { windows::Win32::UI::HiDpi::GetDpiForSystem() as f32 / 96.0 }
    }
    #[cfg(not(windows))]
    {
        1.0
    }
}

/// `View::new` 的 DPI 初值：按系统 DPI，应用可以在 `view()` 里改写。
pub(super) fn default_scale() -> f32 {
    system_scale()
}

/// 单选按钮 / 复选框的尺寸；measure 与 emit 共用同一套换算。
pub(super) fn radio_size(style: &RadioButtonStyle, scale: f32) -> f32 {
    style.diameter / scale
}

pub(super) fn check_box_size(style: &CheckBoxStyle, scale: f32) -> f32 {
    style.size / scale
}

pub(super) fn switch_size(style: &SwitchStyle, scale: f32) -> (f32, f32) {
    (style.width / scale, style.height / scale)
}

pub(super) fn slide_rail_size(style: &NumericSlideRailStyle, scale: f32) -> (f32, f32) {
    (style.width / scale, SLIDE_RAIL_THUMB_SIZE / scale)
}

pub(super) fn drop_down_size(style: &DropDownButtonStyle, scale: f32) -> (f32, f32) {
    (style.width / scale, style.height / scale)
}

/// 每个控件在 measure 里都要用同一份 DPI 换算，集中在这里方便分支。
#[allow(clippy::too_many_arguments)]
pub(super) fn add_radio_button(
    elements: &mut Vec<Element>,
    regions: &mut Vec<Region>,
    rect: Rect,
    drawn: (f32, f32),
    clip: Option<Rect>,
    name: &str,
    style: &RadioButtonStyle,
    progress: f32,
    scale: f32,
) {
    // `style.diameter` 是物理像素；这里换成点，边框固定 1 px、填充差固定 6 px。
    let diameter = (style.diameter / scale).max(8.0 / scale);
    let radius = diameter / 2.0;
    let cx = rect.x + radius;
    let cy = rect.y + radius;
    let border = 1.0 / scale;
    let fill_gap = 6.0 / scale;
    let fore = if style.enabled {
        style.fore_color
    } else {
        disabled_color(style.fore_color)
    };
    let back = if style.enabled {
        style.back_color
    } else {
        disabled_color(style.back_color)
    };
    // 外圈是边框色，内圈是区域底色；选中时再叠一个比边框直径小 6 物理像素的填充圆。
    elements.push(Element::Circle {
        cx,
        cy,
        radius,
        color: fore,
    });
    elements.push(Element::Circle {
        cx,
        cy,
        radius: (radius - border).max(0.0),
        color: back,
    });
    if progress > 0.0 {
        let alpha = (fore.a as f32 * progress).round().clamp(0.0, 255.0) as u8;
        elements.push(Element::Circle {
            cx,
            cy,
            radius: (((diameter - fill_gap) / 2.0).max(0.0)) * progress,
            color: Color::rgba(fore.r, fore.g, fore.b, alpha),
        });
    }
    let shape = super::shift_shape(HitShape::Circle { cx, cy, radius }, drawn);
    if let Some(shape) = super::clip_shape(shape, clip) {
        let mut region = Region::new(name, shape, false);
        region
            .handlers
            .push(("radio_changed".to_owned(), style.group.clone()));
        region.handlers.push((
            "radio_value".to_owned(),
            if style.value { "true" } else { "false" }.to_owned(),
        ));
        if !style.enabled {
            region.handlers.push(("disabled".to_owned(), String::new()));
        }
        regions.push(region);
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn add_check_box(
    elements: &mut Vec<Element>,
    regions: &mut Vec<Region>,
    rect: Rect,
    drawn: (f32, f32),
    clip: Option<Rect>,
    name: &str,
    style: &CheckBoxStyle,
    progress: f32,
    scale: f32,
) {
    // `style.size` / `radius` 是物理像素；这里换成点，边框固定 1 物理像素。
    //
    // 1px 边框必须落在设备像素上：布局给出半个像素的 x 时，边框会被抗锯齿摊到两列，
    // 加上圆角本来就是连续曲线，看起来会像左/右边弯掉。先吸附到设备像素网格再生成路径。
    let size = snap_length((style.size / scale).max(6.0 / scale), scale);
    let radius = (style.radius / scale).clamp(0.0, size * 0.5);
    let border = (1.0 / scale).min(size * 0.5);
    let progress = progress.clamp(0.0, 1.0);
    let x = snap_local(rect.x, drawn.0, scale);
    let y = snap_local(rect.y, drawn.1, scale);
    let fore = if style.enabled {
        style.fore_color
    } else {
        disabled_color(style.fore_color)
    };
    let back = if style.enabled {
        style.back_color
    } else {
        disabled_color(style.back_color)
    };
    let line = if style.enabled {
        style.line_color
    } else {
        disabled_color(style.line_color)
    };

    let outer = squircle_path(x, y, size, size, radius);
    elements.push(Element::Path {
        commands: outer,
        color: fore,
    });

    if style.value && progress >= 1.0 {
        // 动画完成：整块只画一次 fore_color，避免内圈 / 填充交界处的抗锯齿暗缝。
        elements.push(Element::Path {
            commands: check_mark_path(x, y, size, style.check_thickness / scale),
            color: line,
        });
    } else {
        // 未选中（或动画中）先铺区域底色，再用一块从中心长出来的填充盖上去。
        let inner = squircle_path(
            x + border,
            y + border,
            size - border * 2.0,
            size - border * 2.0,
            (radius - border).max(0.0),
        );
        elements.push(Element::Path {
            commands: inner,
            color: back,
        });

        if progress > 0.0 {
            let fill_size = size * progress;
            let fill = squircle_path(
                x + (size - fill_size) * 0.5,
                y + (size - fill_size) * 0.5,
                fill_size,
                fill_size,
                radius * progress,
            );
            elements.push(Element::Path {
                commands: fill,
                color: fade(fore, progress),
            });
            elements.push(Element::Path {
                commands: check_mark_path(x, y, size, style.check_thickness / scale),
                color: fade(line, progress),
            });
        }
    }

    let shape = super::shift_shape(
        HitShape::RoundRect {
            x,
            y,
            width: size,
            height: size,
            radius,
        },
        drawn,
    );
    if let Some(shape) = super::clip_shape(shape, clip) {
        let mut region = Region::new(name, shape, false);
        region.handlers.push((
            "check_box_value".to_owned(),
            if style.value { "true" } else { "false" }.to_owned(),
        ));
        if !style.enabled {
            region.handlers.push(("disabled".to_owned(), String::new()));
        }
        regions.push(region);
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn add_switch(
    elements: &mut Vec<Element>,
    regions: &mut Vec<Region>,
    rect: Rect,
    drawn: (f32, f32),
    clip: Option<Rect>,
    name: &str,
    style: &SwitchStyle,
    progress: f32,
    position: f32,
    scale: f32,
) {
    // 尺寸、边框、滑块内边距都是物理像素；先吸附到设备像素网格，避免 1px 边框发虚。
    let width = snap_length((style.width / scale).max(2.0 / scale), scale);
    let height = snap_length((style.height / scale).max(2.0 / scale), scale);
    let x = snap_local(rect.x, drawn.0, scale);
    let y = snap_local(rect.y, drawn.1, scale);
    let radius = height / 2.0;
    let border = (1.0 / scale).min(height / 2.0);
    let thumb_radius = ((height - SWITCH_THUMB_GAP / scale) / 2.0).max(0.0);
    let progress = progress.clamp(0.0, 1.0);
    let position = position.clamp(0.0, 1.0);
    let border_color = if style.enabled {
        style.border_color
    } else {
        disabled_color(style.border_color)
    };
    let back_color = if style.enabled {
        style.back_color
    } else {
        disabled_color(style.back_color)
    };
    let fill_color = if style.enabled {
        style.fill_color
    } else {
        disabled_color(style.fill_color)
    };
    let on_slider_color = if style.enabled {
        style.on_slider_color
    } else {
        disabled_color(style.on_slider_color)
    };
    let off_slider_color = if style.enabled {
        style.off_slider_color
    } else {
        disabled_color(style.off_slider_color)
    };

    // 外圈胶囊永远是边框色。
    elements.push(Element::Rect {
        x,
        y,
        width,
        height,
        radius,
        color: border_color,
    });
    let inner_x = x + border;
    let inner_y = y + border;
    let inner_width = (width - border * 2.0).max(0.0);
    let inner_height = (height - border * 2.0).max(0.0);
    let inner_radius = ((height - border * 2.0) / 2.0).max(0.0);
    if progress >= 1.0 {
        // 填充完成时不再铺背景：填充色与边框色相同就只留外圈，不同就叠内圈。
        if fill_color != border_color {
            elements.push(Element::Rect {
                x: inner_x,
                y: inner_y,
                width: inner_width,
                height: inner_height,
                radius: inner_radius,
                color: fill_color,
            });
        }
    } else {
        elements.push(Element::Rect {
            x: inner_x,
            y: inner_y,
            width: inner_width,
            height: inner_height,
            radius: inner_radius,
            color: back_color,
        });
        if progress > 0.0 {
            elements.push(Element::Rect {
                x: inner_x,
                y: inner_y,
                width: inner_width,
                height: inner_height,
                radius: inner_radius,
                color: fade(fill_color, progress),
            });
        }
    }

    // 滑块在左右两个圆头中心之间平移；位置已经由 ease-out 算好阻尼。
    let left = x + radius;
    let right = x + width - radius;
    let thumb_cx = left + (right - left) * position;
    // 滑块颜色按方向做分量插值：false → true 是 off → on，true → false 是 on → off。
    let slider_color = if style.value {
        mix_color(off_slider_color, on_slider_color, progress)
    } else {
        mix_color(on_slider_color, off_slider_color, 1.0 - progress)
    };
    elements.push(Element::Circle {
        cx: thumb_cx,
        cy: y + height / 2.0,
        radius: thumb_radius,
        color: slider_color,
    });

    let shape = super::shift_shape(
        HitShape::RoundRect {
            x,
            y,
            width,
            height,
            radius,
        },
        drawn,
    );
    if let Some(shape) = super::clip_shape(shape, clip) {
        let mut region = Region::new(name, shape, false);
        region.handlers.push((
            "switch_value".to_owned(),
            if style.value { "true" } else { "false" }.to_owned(),
        ));
        if !style.enabled {
            region.handlers.push(("disabled".to_owned(), String::new()));
        }
        regions.push(region);
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn add_numeric_slide_rail(
    elements: &mut Vec<Element>,
    regions: &mut Vec<Region>,
    rect: Rect,
    drawn: (f32, f32),
    clip: Option<Rect>,
    name: &str,
    style: &NumericSlideRailStyle,
    scale: f32,
) {
    let width = snap_length((style.width / scale).max(2.0 / scale), scale);
    let x = snap_local(rect.x, drawn.0, scale);
    let y = snap_local(rect.y, drawn.1, scale);
    let thumb_radius = (SLIDE_RAIL_THUMB_SIZE / scale) / 2.0;
    let track_height = (SLIDE_RAIL_TRACK_HEIGHT / scale).min(thumb_radius * 2.0);
    let center_y = y + thumb_radius;
    let track_y = center_y - track_height / 2.0;
    let left = x + thumb_radius;
    let right = (x + width - thumb_radius).max(left);
    let minimum = style.minimum.min(style.maximum);
    let maximum = style.minimum.max(style.maximum);
    let value = style.value.clamp(minimum, maximum);
    let fraction = if maximum == minimum {
        0.0
    } else {
        ((value as f64 - minimum as f64) / (maximum as f64 - minimum as f64)) as f32
    };
    let center_x = left + (right - left) * fraction;
    let slot_color = if style.enabled {
        style.sliding_slot_color
    } else {
        disabled_color(style.sliding_slot_color)
    };
    let slider_color = if style.enabled {
        style.slider_color
    } else {
        // 滑轨的圆形滑块禁用时固定为 0xff888888（不透明中灰）。
        DISABLED_SLIDE_RAIL_THUMB
    };

    // 底层：极细的胶囊滑槽，垂直居中。
    elements.push(Element::Rect {
        x,
        y: track_y,
        width,
        height: track_height,
        radius: track_height / 2.0,
        color: slot_color,
    });
    // 顶层：圆形滑块。
    elements.push(Element::Circle {
        cx: center_x,
        cy: center_y,
        radius: thumb_radius,
        color: slider_color,
    });

    // 只有滑块有命中区域；拖动时窗口壳按这里登记的绝对 x 范围换算 0–1 的值。
    let shape = super::shift_shape(
        HitShape::Circle {
            cx: center_x,
            cy: center_y,
            radius: thumb_radius,
        },
        drawn,
    );
    if let Some(shape) = super::clip_shape(shape, clip) {
        let mut region = Region::new(name, shape, false);
        region.handlers.push((
            "slide_rail_track".to_owned(),
            format!(
                "{},{},{},{},{}",
                drawn.0 + left,
                drawn.0 + right,
                drawn.0 + center_x,
                minimum,
                maximum
            ),
        ));
        if !style.enabled {
            region.handlers.push(("disabled".to_owned(), String::new()));
        }
        regions.push(region);
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn add_drop_down_button<F>(
    elements: &mut Vec<Element>,
    regions: &mut Vec<Region>,
    rect: Rect,
    drawn: (f32, f32),
    clip: Option<Rect>,
    name: &str,
    style: &DropDownButtonStyle,
    measure: &mut F,
    scale: f32,
) where
    F: FnMut(&str, FontSlot, f32) -> (f32, f32),
{
    let width = snap_length((style.width / scale).max(2.0 / scale), scale);
    let height = snap_length((style.height / scale).max(2.0 / scale), scale);
    let x = snap_local(rect.x, drawn.0, scale);
    let y = snap_local(rect.y, drawn.1, scale);
    let radius = (style.radius / scale).clamp(0.0, height * 0.5);
    let pad = DROP_DOWN_TEXT_PADDING / scale;
    let chevron_right = x + width - DROP_DOWN_CHEVRON_RIGHT_PADDING / scale;
    let chevron_half = (DROP_DOWN_CHEVRON_LENGTH / scale) / std::f32::consts::SQRT_2;
    let chevron_cx = chevron_right - chevron_half;
    let chevron_cy = y + height * 0.5;
    let text_right = chevron_cx - chevron_half - DROP_DOWN_CHEVRON_GAP / scale;

    // 圆角矩形底色。
    elements.push(Element::Rect {
        x,
        y,
        width,
        height,
        radius,
        color: style.background,
    });

    // windowless edit 或标签，二选一。
    let edit_left = x + pad;
    let edit_height = height;
    let edit_style = TextEditStyle {
        height: edit_height,
        radius: 0.0,
        fill: Some(style.background),
        border: None,
        border_width: 0.0,
        text_color: Some(style.text_color),
        selection_background: None,
        selection_color: None,
        caret_color: None,
        size: style.size,
        font: FontSlot::Candidate,
        read_only: false,
    };
    // TextEdit 的文本区是元素内部左右各留 height/2 的矩形；标签也与它左对齐。
    let text_left = edit_left + edit_height * 0.5;
    let text_width = (text_right - text_left).max(0.0);
    let mut edit_area = None;
    if style.editable {
        let element_width = (text_width + edit_height).max(edit_height);
        let edit_name = format!("{name}/edit");
        super::text_edit::build(
            elements,
            Rect::new(edit_left, y, element_width, edit_height),
            &edit_name,
            &style.text,
            &edit_style,
        );
        edit_area = Some(cloud_ui_render::HitRect::new(
            text_left,
            y,
            text_width,
            edit_height,
        ));
    } else {
        let label = ellipsize(&style.text, text_width, style.size, measure);
        let (_, text_height) = measure(&label, FontSlot::Candidate, style.size);
        elements.push(Element::Text {
            x: text_left,
            y: y + (edit_height - text_height).max(0.0) * 0.5,
            text: label,
            size: style.size,
            slot: FontSlot::Candidate,
            color: style.text_color,
            italic: false,
        });
    }

    // 右侧两条等长、互相垂直、端点相接的直线；展开时朝上，收起时朝下。
    let apex_y = if style.expanded {
        chevron_cy - chevron_half * 0.5
    } else {
        chevron_cy + chevron_half * 0.5
    };
    let end_y = if style.expanded {
        chevron_cy + chevron_half * 0.5
    } else {
        chevron_cy - chevron_half * 0.5
    };
    let thickness = 1.0 / scale;
    for sign in [-1.0, 1.0] {
        elements.push(Element::Line {
            from: (chevron_cx, apex_y),
            to: (chevron_cx + sign * chevron_half, end_y),
            thickness,
            color: style.chevron_color,
        });
    }

    let shape = super::shift_shape(
        HitShape::RoundRect {
            x,
            y,
            width,
            height,
            radius,
        },
        drawn,
    );
    if let Some(shape) = super::clip_shape(shape, clip) {
        let mut region = Region::new(name, shape, false);
        if let Some(area) = edit_area {
            region
                .pruned
                .push(super::shift_shape(HitShape::Rect(area), drawn));
        }
        region.handlers.push((
            "drop_down_toggle".to_owned(),
            if style.expanded { "true" } else { "false" }.to_owned(),
        ));
        regions.push(region);
    }
}

/// 按可用宽度截断文本，末尾补省略号。
fn ellipsize<F>(text: &str, max_width: f32, size: f32, measure: &mut F) -> String
where
    F: FnMut(&str, FontSlot, f32) -> (f32, f32),
{
    let width = |text: &str, measure: &mut F| measure(text, FontSlot::Candidate, size).0;
    if width(text, measure) <= max_width {
        return text.to_owned();
    }
    let ellipsis = "…";
    let ellipsis_width = width(ellipsis, measure);
    let mut result = String::new();
    for ch in text.chars() {
        result.push(ch);
        if width(&result, measure) + ellipsis_width > max_width {
            result.pop();
            break;
        }
    }
    result.push('…');
    result
}

/// 把局部坐标吸附到设备像素网格；`drawn + local` 才是元素在文档里的绝对位置。
fn snap_local(local: f32, drawn: f32, scale: f32) -> f32 {
    ((drawn + local) * scale).round() / scale - drawn
}

/// 把长度吸附到整数设备像素。
fn snap_length(length: f32, scale: f32) -> f32 {
    (length * scale).round().max(1.0) / scale
}

/// 按亮度转成灰阶值。
fn luminance_gray(color: Color) -> u8 {
    (0.299 * color.r as f32 + 0.587 * color.g as f32 + 0.114 * color.b as f32)
        .round()
        .clamp(0.0, 255.0) as u8
}

/// 禁用态颜色：按亮度转成灰阶，并把不透明度压到一半。
fn disabled_color(color: Color) -> Color {
    let gray = luminance_gray(color);
    let alpha = (color.a as f32 * 0.5).round().clamp(0.0, 255.0) as u8;
    Color::rgba(gray, gray, gray, alpha)
}

/// 按进度淡化颜色（保留原 alpha）。
fn fade(color: Color, progress: f32) -> Color {
    let alpha = (color.a as f32 * progress.clamp(0.0, 1.0)).round() as u8;
    Color::rgba(color.r, color.g, color.b, alpha)
}

/// 按进度对 R / G / B / A 四个分量分别做线性插值。
fn mix_color(from: Color, to: Color, progress: f32) -> Color {
    let progress = progress.clamp(0.0, 1.0);
    let component = |a: u8, b: u8| -> u8 {
        let a = a as f32;
        let b = b as f32;
        (a + (b - a) * progress).round().clamp(0.0, 255.0) as u8
    };
    Color::rgba(
        component(from.r, to.r),
        component(from.g, to.g),
        component(from.b, to.b),
        component(from.a, to.a),
    )
}

/// 连续曲率的圆角矩形：四角是超椭圆象限，在切点处曲率为 0，与直边平滑相接。
///
/// `radius` 是**视觉圆角**：45° 处的切角与半径相同的圆弧一致。超椭圆在同样角区里比圆弧
/// 更“鼓”，所以实际角区沿直边延伸到 `radius × 1.84`，再靠连续曲率把直边揉进角里；
/// 直接把角区取成 `radius` 会让 3px 的角只裁掉不到 1 个像素，看起来仍是个方块。
fn squircle_path(x: f32, y: f32, width: f32, height: f32, radius: f32) -> Vec<PathCommand> {
    let extent = (radius.max(0.0) * squircle_extent_scale()).min(width.min(height) * 0.5);
    let mut commands = Vec::with_capacity(SQUIRCLE_SEGMENTS * 4 + 6);
    if extent <= f32::EPSILON {
        commands.push(PathCommand::MoveTo(x, y));
        commands.push(PathCommand::LineTo(x + width, y));
        commands.push(PathCommand::LineTo(x + width, y + height));
        commands.push(PathCommand::LineTo(x, y + height));
        commands.push(PathCommand::Close);
        return commands;
    }

    let half_pi = std::f32::consts::FRAC_PI_2;
    commands.push(PathCommand::MoveTo(x + extent, y));
    commands.push(PathCommand::LineTo(x + width - extent, y));
    push_squircle_corner(
        &mut commands,
        (x + width - extent, y + extent),
        1.0,
        -1.0,
        extent,
        0.0,
        half_pi,
    );
    commands.push(PathCommand::LineTo(x + width, y + height - extent));
    push_squircle_corner(
        &mut commands,
        (x + width - extent, y + height - extent),
        1.0,
        1.0,
        extent,
        half_pi,
        0.0,
    );
    commands.push(PathCommand::LineTo(x + extent, y + height));
    push_squircle_corner(
        &mut commands,
        (x + extent, y + height - extent),
        -1.0,
        1.0,
        extent,
        0.0,
        half_pi,
    );
    commands.push(PathCommand::LineTo(x, y + extent));
    push_squircle_corner(
        &mut commands,
        (x + extent, y + extent),
        -1.0,
        -1.0,
        extent,
        half_pi,
        0.0,
    );
    commands.push(PathCommand::Close);
    commands
}

/// 让超椭圆在 45° 处的切角等于同半径圆弧所需的角区放大倍数。
fn squircle_extent_scale() -> f32 {
    // 圆弧：d = (√2 - 1) × radius；超椭圆：d = √2 × extent × (1 - 2^(-1/n))。
    let superellipse = std::f32::consts::SQRT_2 * (1.0 - 0.5_f32.powf(1.0 / SQUIRCLE_EXPONENT));
    (std::f32::consts::SQRT_2 - 1.0) / superellipse
}

/// 追加一个角的超椭圆象限；`(sx, sy)` 是从圆心指向角点的方向。
#[allow(clippy::too_many_arguments)]
fn push_squircle_corner(
    commands: &mut Vec<PathCommand>,
    center: (f32, f32),
    sx: f32,
    sy: f32,
    radius: f32,
    from: f32,
    to: f32,
) {
    for step in 1..=SQUIRCLE_SEGMENTS {
        let t = from + (to - from) * step as f32 / SQUIRCLE_SEGMENTS as f32;
        let u = t.sin().max(0.0).powf(2.0 / SQUIRCLE_EXPONENT);
        let v = t.cos().max(0.0).powf(2.0 / SQUIRCLE_EXPONENT);
        commands.push(PathCommand::LineTo(
            center.0 + sx * radius * u,
            center.1 + sy * radius * v,
        ));
    }
}

/// 对勾两段中心线的长度（相对边框边长）。
///
/// 短段约 `0.275 × size`、长段约 `0.425 × size`；18px 时约为 4.95px 与 7.65px。
const CHECK_SHORT: f32 = 0.275;
const CHECK_LONG: f32 = 0.425;

/// 对勾中心线的三个点：短段起点、拐点、长段终点；两段互相垂直，按外接框居中。
fn check_mark_points(x: f32, y: f32, size: f32) -> [(f32, f32); 3] {
    let unit = std::f32::consts::FRAC_1_SQRT_2;
    let short = size * CHECK_SHORT;
    let long = size * CHECK_LONG;
    let joint_x = x + size * 0.5 - (long - short) * 0.5 * unit;
    let joint_y = y + size * 0.5 + long * 0.5 * unit;
    [
        (joint_x - short * unit, joint_y - short * unit),
        (joint_x, joint_y),
        (joint_x + long * unit, joint_y - long * unit),
    ]
}

/// 对勾：两段互相垂直、端点相接的折线；按给定线宽描成一条闭合路径。
fn check_mark_path(x: f32, y: f32, size: f32, thickness: f32) -> Vec<PathCommand> {
    stroke_polyline(&check_mark_points(x, y, size), thickness)
}

/// 一条两段折线的描边轮廓（斜接，带平头端点）。
fn stroke_polyline(points: &[(f32, f32)], thickness: f32) -> Vec<PathCommand> {
    let (p0, p1, p2) = (points[0], points[1], points[2]);
    let half = (thickness * 0.5).max(0.0);
    let d01 = unit_vector(p0, p1);
    let d12 = unit_vector(p1, p2);
    let n01 = (-d01.1, d01.0);
    let n12 = (-d12.1, d12.0);
    let offset = |p: (f32, f32), n: (f32, f32), sign: f32| {
        (p.0 + n.0 * half * sign, p.1 + n.1 * half * sign)
    };

    let start_plus = offset(p0, n01, 1.0);
    let start_minus = offset(p0, n01, -1.0);
    let joint_plus = offset(p1, n01, 1.0);
    let joint_minus = offset(p1, n01, -1.0);
    let end_plus = offset(p2, n12, 1.0);
    let end_minus = offset(p2, n12, -1.0);
    let next_plus = offset(p1, n12, 1.0);
    let next_minus = offset(p1, n12, -1.0);

    let miter_plus = line_intersection(start_plus, d01, next_plus, d12).unwrap_or(joint_plus);
    let miter_minus = line_intersection(start_minus, d01, next_minus, d12).unwrap_or(joint_minus);

    vec![
        PathCommand::MoveTo(start_plus.0, start_plus.1),
        PathCommand::LineTo(miter_plus.0, miter_plus.1),
        PathCommand::LineTo(end_plus.0, end_plus.1),
        PathCommand::LineTo(end_minus.0, end_minus.1),
        PathCommand::LineTo(miter_minus.0, miter_minus.1),
        PathCommand::LineTo(start_minus.0, start_minus.1),
        PathCommand::Close,
    ]
}

fn unit_vector(from: (f32, f32), to: (f32, f32)) -> (f32, f32) {
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let length = (dx * dx + dy * dy).sqrt();
    if length <= f32::EPSILON {
        (1.0, 0.0)
    } else {
        (dx / length, dy / length)
    }
}

/// 两条无限直线的交点；平行时返回 `None`。
fn line_intersection(
    a: (f32, f32),
    da: (f32, f32),
    b: (f32, f32),
    db: (f32, f32),
) -> Option<(f32, f32)> {
    let denominator = da.0 * db.1 - da.1 * db.0;
    if denominator.abs() <= f32::EPSILON {
        return None;
    }
    let t = ((b.0 - a.0) * db.1 - (b.1 - a.1) * db.0) / denominator;
    Some((a.0 + da.0 * t, a.1 + da.1 * t))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::StackStyle;

    fn measure(text: &str, _slot: FontSlot, size: f32) -> (f32, f32) {
        (text.chars().count() as f32 * size * 0.6, size * 1.25)
    }

    #[test]
    fn radio_button_draws_fill_only_when_selected() {
        let mut view = View::new(120.0, 80.0);
        view.set_dpi(96);
        view.column(StackStyle::gap(8.0), |ui| {
            ui.radio_button(
                "off",
                RadioButtonStyle {
                    group: "g".to_owned(),
                    index: 0,
                    ..RadioButtonStyle::default()
                },
            );
            ui.radio_button(
                "on",
                RadioButtonStyle {
                    group: "g".to_owned(),
                    index: 1,
                    value: true,
                    ..RadioButtonStyle::default()
                },
            );
        });
        let document = view.build(measure);
        let radii: Vec<f32> = document
            .elements
            .iter()
            .filter_map(|element| match element {
                Element::Circle { radius, .. } => Some(*radius),
                _ => None,
            })
            .collect();
        assert_eq!(radii.len(), 5, "未选中 2 个圆，选中再加 1 个填充圆");
        assert!(radii.contains(&9.0), "外圆半径 18 / 2 = 9：{radii:?}");
        assert!(radii.contains(&8.0), "内圆半径 9 - 1 = 8：{radii:?}");
        assert!(
            radii.contains(&6.0),
            "填充圆直径 18 - 6 = 12，半径 6：{radii:?}"
        );
        assert_eq!(document.regions.len(), 2);
        assert_eq!(document.regions[0].name, "off");
        assert_eq!(
            document.regions[1].handlers,
            [
                ("radio_changed".to_owned(), "g".to_owned()),
                ("radio_value".to_owned(), "true".to_owned()),
            ]
        );
    }

    #[test]
    fn radio_button_keeps_physical_border_and_gap_at_higher_dpi() {
        let mut view = View::new(120.0, 80.0);
        view.set_dpi(144);
        view.radio_button(
            "on",
            RadioButtonStyle {
                group: "g".to_owned(),
                value: true,
                ..RadioButtonStyle::default()
            },
        );
        let document = view.build(measure);
        let radii: Vec<f32> = document
            .elements
            .iter()
            .filter_map(|element| match element {
                Element::Circle { radius, .. } => Some(*radius),
                _ => None,
            })
            .collect();
        assert!(radii.contains(&6.0), "外圆半径 6 点：{radii:?}");
        assert!(
            radii
                .iter()
                .any(|radius| (*radius - 16.0 / 3.0).abs() < 0.01),
            "内圆 6 - 2/3 = 5.333 点：{radii:?}"
        );
        assert!(radii.contains(&4.0), "填充圆半径 4 点：{radii:?}");
    }

    #[test]
    fn radio_groups_read_and_set_their_selected_index() {
        let mut view = View::new(160.0, 80.0);
        view.set_dpi(96);
        view.radio_button(
            "a",
            RadioButtonStyle {
                group: "g".to_owned(),
                index: 10,
                ..RadioButtonStyle::default()
            },
        );
        view.radio_button(
            "b",
            RadioButtonStyle {
                group: "g".to_owned(),
                index: 20,
                ..RadioButtonStyle::default()
            },
        );
        assert_eq!(view.radio_group_get_value("g"), -1);
        assert!(view.radio_group_set_value("g", 20));
        assert_eq!(view.radio_group_get_value("g"), 20);
        assert!(!view.radio_group_set_value("没有这一组", 0));
        let document = view.build(measure);
        assert!(document.animating, "false → true 启动 80ms 填充动画");
    }

    #[test]
    fn check_box_mark_uses_the_requested_segment_lengths() {
        let points = check_mark_points(0.0, 0.0, 18.0);
        let length =
            |a: (f32, f32), b: (f32, f32)| ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
        let short = length(points[0], points[1]);
        let long = length(points[1], points[2]);
        assert!((short - 4.95).abs() < 0.01, "短段 18px 时应约 4.95px");
        assert!((long - 7.65).abs() < 0.01, "长段 18px 时应约 7.65px");
        assert!((long - short - 2.7).abs() < 0.01, "两段长度差约 2.7px");
        let first = (points[1].0 - points[0].0, points[1].1 - points[0].1);
        let second = (points[2].0 - points[1].0, points[2].1 - points[1].1);
        assert!(
            (first.0 * second.0 + first.1 * second.1).abs() < 0.01,
            "两段仍然互相垂直"
        );
    }

    #[test]
    fn check_box_draws_fill_and_mark_only_when_selected() {
        let mut view = View::new(80.0, 60.0);
        view.set_dpi(96);
        view.column(StackStyle::gap(8.0), |ui| {
            ui.check_box("off", CheckBoxStyle::default());
            ui.check_box(
                "on",
                CheckBoxStyle {
                    value: true,
                    ..CheckBoxStyle::default()
                },
            );
        });
        let document = view.build(measure);
        let paths: Vec<Color> = document
            .elements
            .iter()
            .filter_map(|element| match element {
                Element::Path { color, .. } => Some(*color),
                _ => None,
            })
            .collect();
        assert_eq!(
            paths.len(),
            4,
            "未选中：外框 + 内圈；选中：外框 + 对勾（填充和外框同色，合并成一次）"
        );
        assert_eq!(
            document.regions[1].handlers,
            [("check_box_value".to_owned(), "true".to_owned())]
        );
    }

    #[test]
    fn switch_draws_track_and_thumb_on_the_correct_side() {
        let mut view = View::new(120.0, 80.0);
        view.set_dpi(96);
        view.column(StackStyle::gap(8.0), |ui| {
            ui.switch("off", SwitchStyle::default());
            ui.switch(
                "on",
                SwitchStyle {
                    value: true,
                    ..SwitchStyle::default()
                },
            );
        });
        let document = view.build(measure);
        let circles: Vec<(f32, f32, f32)> = document
            .elements
            .iter()
            .filter_map(|element| match element {
                Element::Circle { cx, cy, radius, .. } => Some((*cx, *cy, *radius)),
                _ => None,
            })
            .collect();
        assert_eq!(circles.len(), 2);
        assert!((circles[0].0 - 9.0).abs() < 0.01, "关闭时滑块在左");
        assert!((circles[1].0 - 36.0).abs() < 0.01, "打开时滑块在右");
        assert!((circles[0].2 - 6.0).abs() < 0.01, "直径 = 18 - 6");
        assert_eq!(
            document.regions[1].handlers,
            [("switch_value".to_owned(), "true".to_owned())]
        );
    }

    #[test]
    fn switch_colors_follow_border_and_back_by_default() {
        let style = SwitchStyle::new(Color::rgb(1, 2, 3), Color::rgb(4, 5, 6));
        assert_eq!(style.fill_color, Color::rgb(1, 2, 3));
        assert_eq!(style.on_slider_color, Color::rgb(4, 5, 6));
        assert_eq!(style.off_slider_color, Color::rgb(1, 2, 3));
    }

    #[test]
    fn slide_rail_only_writes_the_thumb_region_and_its_geometry() {
        let mut view = View::new(160.0, 60.0);
        view.set_dpi(96);
        view.numeric_slide_rail(
            "rail",
            NumericSlideRailStyle {
                value: 50,
                minimum: 0,
                maximum: 100,
                ..NumericSlideRailStyle::default()
            },
        );
        let document = view.build(measure);
        assert_eq!(document.regions.len(), 1);
        let region = &document.regions[0];
        assert!(matches!(region.shape, HitShape::Circle { .. }));
        let track = region
            .handlers
            .iter()
            .find(|(event, _)| event == "slide_rail_track")
            .map(|(_, value)| value.as_str())
            .expect("滑轨应带拖动几何");
        let parts: Vec<&str> = track.split(',').collect();
        assert_eq!(parts.len(), 5);
        assert_eq!(parts[0], "9", "左端 = 滑块半径");
        assert_eq!(parts[1], "111", "右端 = width - 滑块半径");
        assert_eq!(parts[2], "60", "中间值在正中央");
        assert_eq!(parts[3], "0");
        assert_eq!(parts[4], "100");
    }

    #[test]
    fn drop_down_button_ellipsizes_labels_and_prunes_the_edit_host() {
        let mut view = View::new(300.0, 80.0);
        view.set_dpi(96);
        view.drop_down_button(
            "label",
            DropDownButtonStyle {
                text: "一段很长很长的下拉按钮文本".to_owned(),
                width: 100.0,
                ..DropDownButtonStyle::default()
            },
        );
        let document = view.build(measure);
        let label = document
            .elements
            .iter()
            .find_map(|element| match element {
                Element::Text { text, .. } => Some(text.clone()),
                _ => None,
            })
            .expect("标签模式应生成文字");
        assert!(label.ends_with('…'), "超宽标签应补省略号：{label}");

        let mut view = View::new(300.0, 80.0);
        view.set_dpi(96);
        view.drop_down_button(
            "edit",
            DropDownButtonStyle {
                editable: true,
                ..DropDownButtonStyle::default()
            },
        );
        let document = view.build(measure);
        assert!(
            document.elements.iter().any(|element| matches!(
                element,
                Element::TextEdit(edit) if edit.region_name == "edit/edit"
            )),
            "editable 应生成 windowless edit"
        );
        assert_eq!(document.regions[0].name, "edit");
        assert_eq!(
            document.regions[0].pruned.len(),
            1,
            "编辑区应从按钮命中区域里剪掉"
        );
    }

    #[test]
    fn snap_length_lands_on_device_pixels() {
        assert!((snap_length(18.0, 1.5) - 18.0).abs() < 0.01);
        assert!((snap_length(18.2, 1.5) - 18.0).abs() < 0.01);
        assert!((snap_local(10.2, 0.0, 1.5) - 10.0).abs() < 0.01);
    }
}
