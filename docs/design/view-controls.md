# View 控件：单选、复选、开关、滑轨、下拉与自绘面板

状态：已实现。

本文描述 `View` 里 5 个带物理像素尺寸 / 动画的控件，以及由 `drop_down_button` 搭出的复合控件
“下拉式列表”“日期选择”，最后是应用自由绘制的 `self_drawing_panel`。容器、列表盒与布局本身见
[`container.md`](container.md)、[`list-box.md`](list-box.md)、[`ui-layout.md`](ui-layout.md)。

## 1. 共同约定

- **物理像素与点**：单选、复选、开关、滑轨的直径 / 边长 / 轨道等尺寸按**物理像素**写，
  `View::set_dpi(ctx.dpi())` 把它们换算成点；`drop_down_button` 的宽高、圆角、文字内边距与箭头尺寸按**点**写，
  随窗口 DPI 自动缩放（和普通按钮 / 编辑框一致），只有描边线宽固定 1 物理像素。
  不调 `set_dpi` 时按系统 DPI（`GetDpiForSystem`）。编辑框、文本按钮 / 图标按钮、面板、篮子、按钮滑轨、
  对话框按钮等带边框控件的边框线宽也统一按**物理像素**解释（缺省 1px，至少 1px，不随 DPI 缩放）。
- **尺寸吸附**：复选框、开关、滑轨、下拉按钮在绘制前把坐标与长度吸附到设备像素网格，
  1px 边框不会被抗锯齿摊成两列。
- **禁用态**：`enabled == false` 时整体按亮度转灰阶并压到一半不透明度。滑轨的圆形滑块例外，
  固定为 `0xff888888`。命中区域带 `disabled` 处理器，窗口壳命中后吞掉这次点击，
  不派 `RegionClicked` / `*Changed`，也不透传给下层区域。
- **按下即切换**：单选按钮、复选框、开关、下拉按钮在 `WM_LBUTTONDOWN` 就派事件；
  普通按钮仍是“按下 + 在同一点松开”才派 `RegionClicked`。
- **动画帧**：`View::build` 把这一帧是否还有动画写进 `Document.animating`；
  `cloud-ui` 窗口壳为 true 时每 16ms 重绘一帧，动画结束自动停。
  动画状态按控件名存在 UI 线程的 `thread_local!` 表里，跨帧接续。
- **辅助窗口动画**：下拉列表、日历、颜色 / 字体选择这些复合控件弹出的辅助窗口强制开启
  200ms 高度动画（出现 1 → 目标高度，关闭前缩回 1 点再销毁），动画期间输入屏蔽；
  由 `WindowOptions::use_window_animation` / `window_animation_time` 驱动。

## 2. radio_button（单选按钮）

```rust
pub struct RadioButtonStyle {
    pub group: String,
    pub index: u64,
    pub value: bool,
    pub enabled: bool,
    pub fore_color: Color,
    pub back_color: Color,
    pub diameter: f32, // 物理像素，缺省 18
}
```

`View::radio_button(name, style)` 是叶子控件（`NodeKind::Control`，尺寸固定为 `diameter`）。

- 绘制三层：外圆 `fore_color`、内圆 `back_color`、`value == true` 时再叠一个填充圆。
  边框固定 1 物理像素；填充圆直径比边框小 6 物理像素。
- 填充动画 80ms：`false → true` 时半径从 0 长到 `(diameter - 6) / 2`，不透明度 0 → 255；
  `true → false` 反向收缩。首次显示就选中时不播入场动画。
- 命中区域是圆；处理器：
  - `radio_changed` → `group`；
  - `radio_value` → `"true"` / `"false"`；
  - 禁用时追加 `disabled`。
- 按下时派 `AppEvent::RegionClicked(name)`；如果按下前 `value == false`，再派
  `AppEvent::RadioButtonChanged { name, group, value: true }`。点击已选中的按钮不重复派。
- 同组互斥由应用维护：收到 `RadioButtonChanged` 后把同组其他按钮置 false。
- `View::radio_group_get_value(group) -> i64`：返回组内 `value == true` 的 `index`，全 false 返回 `-1`。
- `View::radio_group_set_value(group, index) -> bool`：把该组 `index` 置 true、其他置 false，
  状态变化时启动 80ms 动画；找不到 group / index 返回 false。
- 同一 group 里 `index` 重复时 `radio_button` 直接 panic。`radio_group_get_value` / `set_value`
  要在这一组按钮都加进 `View` 之后调用。

## 3. check_box（复选框）

```rust
pub struct CheckBoxStyle {
    pub value: bool,
    pub enabled: bool,
    pub fore_color: Color,
    pub back_color: Color,
    pub line_color: Color,
    pub check_thickness: f32, // 物理像素，缺省 1
    pub size: f32,            // 物理像素，缺省 18
    pub radius: f32,          // 物理像素，缺省 8
}
```

`View::check_box(name, style)` 是叶子控件（`NodeKind::Control`，尺寸固定为 `size`）。

- 形状是**连续曲率圆角矩形**：四角为指数 4 的超椭圆象限，在切点处曲率为 0，与直边平滑相接。
  `radius` 是视觉圆角（45° 切角与同半径圆弧一致），实际角区沿直边延伸到约 `1.84 × radius`，
  最多到边长的一半；再大就退化成整块超椭圆。这样小半径也能看出圆润，不会被直边吃掉。
- 未选中：外圈 `fore_color`，内圈同形 `back_color` 抠出空白；边框固定 1 物理像素。
- 选中：整块只画一次 `fore_color`（边框与填充合并，避免两条抗锯齿边之间出现暗缝），
  再画 `line_color` 的对勾。对勾是两条互相垂直、端点相接的直线，短段约 `0.275 × size`、
  长段约 `0.425 × size`，线宽 `check_thickness`。
- 动画 80ms：填充块从中心长大 / 收缩，不透明度同步渐变；对勾随同一进度淡入 / 淡出。
  首次显示就选中时直接满格。
- 命中区域是圆角矩形；处理器：`check_box_value` → `"true"` / `"false"`，禁用时追加 `disabled`。
- 按下时派 `AppEvent::RegionClicked(name)`，并派
  `AppEvent::CheckBoxChanged { name, value }`，`value` 是取反后的新值。
- 复选框没有分组 / 序号，也没有按组读写接口。

## 4. switch（开关）

```rust
pub struct SwitchStyle {
    pub value: bool,
    pub enabled: bool,
    pub border_color: Color,
    pub back_color: Color,
    pub fill_color: Color,
    pub on_slider_color: Color,
    pub off_slider_color: Color,
    pub height: f32, // 物理像素，缺省 18
}
```

`View::switch(name, style)` 是叶子控件（`NodeKind::Control`，尺寸为 `SwitchStyle::width() × height`）。
轨道宽度不再独立配置，固定为 **高度 × 2 + 2 物理像素**（由 `SwitchStyle::width()` 计算）。

- **颜色缺省关系**：`SwitchStyle::new(border, back)` 和 `sync_colors()` 把
  `fill_color = border_color`、`on_slider_color = back_color`、`off_slider_color = border_color`。
  需要独立配色时直接改字段，不要调 `sync_colors()`。
- 胶囊轨道：圆角半径 = 高度 / 2；外圈永远 `border_color`；关闭时内圈铺 `back_color`，
  打开时铺 `fill_color`。填充色与边框色相同时不再叠内圈，避免交界暗缝。
- 圆形滑块直径 = 高度 - 6 物理像素，圆心在左右两个圆头中心之间；
  `false` 在左端用 `off_slider_color`，`true` 在右端用 `on_slider_color`。
- 动画 240ms：填充不透明度线性 0 ↔ 255；滑块位置走 ease-out（初速最快、末速 0），
  滑块颜色按 R / G / B / A 分量分别插值：`false → true` 是 off → on，`true → false` 反向。
- 命中区域是胶囊；处理器：`switch_value` → `"true"` / `"false"`，禁用时追加 `disabled`。
- 按下时派 `AppEvent::RegionClicked(name)` 和
  `AppEvent::SwitchChanged { name, value }`，`value` 是取反后的新值。

## 4.1 带文字的衍生控件

`View::check_box_with_label` / `radio_button_with_label` / `switch_with_label` 由
“基础控件 + 静态 `label` + 整行命中层”组成：

- 基础控件的样式、动画、命中区域和事件与原来的 `check_box` / `radio_button` / `switch` 完全一致；
- 文字是普通 `LabelStyle`，不响应任何事件；行宽不够时按剩余宽度截断成“…”（`Widget::Label` +
  `Node::truncate`），不会盖到旁边的控件；放进自动列网格（`grid` + `min_item_width`）时随单元格宽度自适应；
- 额外加一层整行透明的 `hit_surface`，带同样的 `check_box_value` / `switch_value` /
  `radio_changed` + `radio_value` 处理器；鼠标点文字或行内空白都会切换；
- `enabled == false` 时整行追加 `disabled`，文字与基础控件一起转灰；
- 键盘焦点仍落在基础控件上，Space / Enter 的 `ControlActivated` 与结构化 `LayoutEvent` 不变。

## 5. numeric_slide_rail（数值滑轨）

```rust
pub struct NumericSlideRailStyle {
    pub value: i64,
    pub minimum: i64,
    pub maximum: i64,
    pub enabled: bool,
    pub width: f32, // 物理像素，缺省 120
    pub sliding_slot_color: Color,
    pub slider_color: Color,
}
```

`View::numeric_slide_rail(name, style)` 是叶子控件（`NodeKind::Control`，尺寸 `width × 18`）。

- `value` 夹在 `[min(minimum, maximum), max(minimum, maximum)]` 之间。
- 底层滑槽：胶囊矩形，高度固定 6 物理像素、圆角 3，垂直居中。
- 顶层滑块：圆，直径 18 物理像素，圆心在 `[9, width - 9]` 之间按
  `(value - minimum) / (maximum - minimum)` 线性移动；`minimum == maximum` 时停在最左端。
- **只有滑块写命中区域**，滑槽不响应鼠标。区域处理器 `slide_rail_track` 的载荷是
  `left,right,center,min,max`（绝对文档 x、当前滑块中心、数值范围），窗口壳用它算拖拽。
- 在滑块上按下：窗口壳进入 `SlideDrag`，`SetCapture` 捕获鼠标，不再派 `RegionClicked`；
  `WM_MOUSEMOVE` 按 `x - grab` 换算新值并派 `AppEvent::SlideRailChanged { name, value }`；
  松开时补最后一帧；`WM_CAPTURECHANGED` 直接结束拖拽。移出控件也能继续拖。
- 拖动期间滑块按**连续位置**跟手（不按整数值跳动），`value` 仍按 `step=1` 取整；松开后
  滑块回到整数值对应的位置。连续位置按 `(窗口句柄, 控件名)` 保存在线程本地，窗口之间互不影响。
- 禁用时滑槽灰阶半透明，圆形滑块固定 `0xff888888`；区域带 `disabled`，点击被吞掉。

## 6. drop_down_button（下拉式按钮）

```rust
pub struct DropDownButtonStyle {
    pub text: String,
    pub editable: bool,
    pub expanded: bool,
    pub width: f32,  // 点，缺省 220
    pub height: f32, // 点，缺省 32
    pub radius: f32, // 点，缺省 6
    pub background: Color,
    pub text_color: Color,
    pub chevron_color: Color,
    pub size: f32, // 字号（点）
}
```

`View::drop_down_button(name, style)` 是叶子控件（`NodeKind::Control`，尺寸 `width × height`，单位点）。
宽高、圆角、文字左右内边距（12 点）、箭头留白（右 12 点 / 文字间隔 8 点）与箭头线长（7.5 点）
都按点参与布局和绘制，所以 150% / 200% DPI 下整体等比放大，移动窗口到另一块显示器后也会自动跟随 `ctx.dpi()` 重新计算。

- 结构：圆角矩形底色；中间的文字区或标签；右侧两条**等长、互相垂直、端点相接**的
  1 物理像素直线，单条长 7.5 点。
- `editable == true`：`AppLayout` 会为 `name/edit` 登记自绘编辑器（`cloud-ui-text::Editor`），
  文字、选区、光标和组合串都画在文字区里；焦点 / 键鼠 / IME 由布局统一路由，文字变化走
  `LayoutEvent::TextChanged { name: "name/edit", text }`。
  直接调用 `View::drop_down_button` 且没有提供编辑器状态时按普通标签绘制。
  `editable == false`：生成 `Element::Text` 标签，超宽时按字符截断并补 `…`。
- 箭头：`expanded == true` 朝上（／＼），`false` 朝下（＼／）。
- 命中区域是整块圆角矩形；文字区有自绘编辑器时从区域里**剪除**（`Region.pruned`），
  点文字区只落光标，不切换展开。
- 按下非编辑区派 `AppEvent::RegionClicked(name)` 和
  `AppEvent::DropDownButtonChanged { name, expanded }`，`expanded` 是切换后的状态。

## 7. drop_down_list（下拉式列表，复合控件）

下拉式列表不是 `View` 里的单个 widget，而是 **`drop_down_button` + 一个独立列表窗口** 组成的
复合控件。框架不提供资产模板，复用方按本节自己搭。

> 通过 `view::ComboBox` 或 `AppLayout` 的 `combo_box` 节点使用时，列表窗口的布局由控件内置，
> 页面 JSON 只需要声明按钮、选项与尺寸，不需要也不应该再定义一份弹窗布局。本节描述的是控件
> 内部组成，供排障或自建变体参考。

### 7.1 组成

- **按钮**：`View::drop_down_button(name, style)`；应用自己保存 `text` 与 `expanded`。
- **列表窗口**：`Context::open_window(WindowOptions, app)` 创建的普通独立窗口；
  内容只放一个列表盒（`View::list_box`）。它**不是** `AuxiliaryWindowTemplate` 资产，
  没有资产克隆 / 焦点桥接那套生命周期。
- **选择通道**：UI 线程共享的 `Rc<RefCell<Option<String>>>`。列表窗口点行写入，
  主窗口在 `update` 里取走并写回按钮的 `text`。
- **生命周期**：主窗口保存 `Option<WindowId>`；`Rc<Cell<bool>>` 防止重复打开。
  列表窗口的 `Drop` 复位打开标记。

### 7.2 打开流程

1. 应用收到 `AppEvent::DropDownButtonChanged { name, expanded: true }`；
2. 在 `update` 里用 `Context::region_screen_rect(name)` 取按钮**上一帧**的屏幕矩形
   （内容点 → 屏幕物理像素）。区域快照来自上一帧，所以这里必须用 `update`，`view` 里拿不到；
3. 建列表窗口：

   ```rust
   WindowOptions {
       allow_resize: false,
       top_most: true,
       movable: false,
       shadow: true,
       corner_radius: 8.0,
       size: (按钮宽度点, 列表高度点),
       ..WindowOptions::default()
   }
   ```

4. 保存返回的 `WindowId`，用 `WindowId::raw()` 调外部 `SetWindowPos`，把列表窗口的
   **客户区左上角**放到按钮左下角下方：

   - `x = 按钮屏幕 left - ctx.shadow_margin()`
   - `y = 按钮屏幕 bottom + 8 - ctx.shadow_margin()`

   阴影留白必须从外框坐标里减掉，否则分层窗口的可见内容会比按钮低一截。
   间隔 8 是**物理像素**；`region_screen_rect` 返回的也是物理像素，不再乘 DPI。
5. 列表窗口的 `view` 只放列表盒：

   - 行名规则是 `列表名#原下标`（`ListItem::action` 自己写）；
   - `ListBoxStyle::border_width = 0.0`，与窗口圆角背景融为一体，不要列表边框；
   - 列表窗口自己记 `MouseMoved` / `MouseLeft`，每帧 `view.pointer(x, y)`，
     行用 `hover` 色高亮；
   - 点行时把文本写进共享选择通道，对主窗口句柄 `InvalidateRect(owner_hwnd, None, false)`
     唤醒主窗口，再 `ctx.close()` 关掉自己。

### 7.3 收起、移动与主题

- **收起**：收到 `DropDownButtonChanged { expanded: false }` 时调用保存的
  `WindowId::close()`，清掉 `WindowId` / 打开标记；列表窗口的 `Drop` 也会复位打开标记。
  按钮点自己一下不会自动关列表，收起由应用统一处理。
- **跟随主窗口移动**：主窗口 `WM_MOVE` 派 `AppEvent::Moved`；应用收到后重新用
  `region_screen_rect` 摆放列表窗口。
- **位置**：列表窗口内容区**左侧与按钮左侧对齐**，**宽度与按钮宽度一致**；通常位于按钮正下方，
  内容区顶部与按钮底部间隔 **8 物理像素**。若下方放不下（窗口底部超出工作区），改为按钮正上方，
  内容区底部与按钮顶部间隔 **8 物理像素**。位置按按钮的屏幕矩形和辅助窗口自己的阴影留白计算，
  不使用 owner 窗口的留白。
- **禁止拖动 / 缩放**：列表窗口的辅助窗口部分 `allow_mouse_drag` 始终为 `false`，对应实现
  `movable = false`、`allow_resize = false`。窗口壳的 `WM_NCHITTEST` 不返回 `HTCAPTION`，并在
  `WM_SYSCOMMAND` 里吞掉 `SC_MOVE` / `SC_SIZE`。
- **无标题 / 无列表边框**：`caption_height: None`（所有窗口统一无边框分层窗口），
  列表盒 `border_width = 0`，窗口圆角和阴影负责外轮廓。
- **topmost**：列表窗口 `top_most: true`，确保盖在按钮所在窗口上方。
- **主题**：主窗口与列表窗口统一使用 `Theme::default()`；不再维护深浅主题切换标记。
- **窗口尺寸变化**：若按钮所在布局随窗口尺寸变化，还要在 `Resized` 后重排列表窗口；
  移动由 `Moved` 负责。
- **焦点**：主窗口 `Focused(false)` 只在 `GetForegroundWindow()` 既不是主窗口、也不是列表窗口时
  才收起；`no_activate` 辅助窗自身成为前台时不能关。
- **互斥**：同一宿主有多个下拉式辅助窗口时，打开一个前先 `close()` 另一个，避免两个顶层弹出窗
  反复抢焦点 / z-order。

### 7.4 和自绘编辑器的关系

- `editable == true` 时按钮文字区由 `AppLayout` 的自绘编辑器接管，名字是 `name/edit`；
- 用户输入同步成过滤串，提交后写回同一个 `text`，所以标签模式和编辑模式看到的内容一致；
- 按钮命中区域已经把文字区剪掉，点文字只落光标 / 选区，不会展开列表。

### 7.5 复用时要注意

- 这个模式已经收进 `view::ComboBox`（选择 / 过滤 / 自由文本）；需要纯列表时仍可按本节自建；
- 列表窗口是普通独立窗口，用 `Context::open_window` 创建；要并入 IME 辅助窗口体系，
  需要换成 `AuxiliaryWindowTemplate` 的模态 / 焦点管理；
- 列表窗口是 `top_most`，所有 Cloud UI 窗口都是无边框分层窗口；
- `WindowOptions::movable` 缺省 `true`，列表窗口显式设 `false`；缩放另由 `allow_resize` 控制，缺省 `false`。

## 8. calendar_box（日期选择，复合控件）

`view::CalendarBox` 与下拉式列表同源：`drop_down_button`（强制 `editable = false`）+
一个 `no_activate` 辅助窗口。窗口内容是一块自绘面板，完整绘制与交互在
[`app-host.md`](app-host.md) 的“8.2 日期选择”里描述。要点：

> 通过 `AppLayout` 的 `calendar_box` 节点使用时，日历辅助窗口的布局与尺寸由控件内置，
> 页面 JSON 不描述弹窗布局。下面列的是控件实现要点。

- 状态：`selected` / `expanded` / `enabled` / `placeholder` / `month_mode`；`sync()` + `handle(ctx, event)`，
  `take_changed()` 返回一次新日期；
- 展开窗口在日期模式固定 7 列 × 6 行，面板尺寸由 `CalendarStyle` 的格子边长 / 内边距 / 行高算出；
- `month_mode`（月份模式）缺省 `false`：单击标题 `YYYY年MM月` 在日期 / 月份模式间切换，窗口里的
  切换写回 `CalendarBox::month_mode()`；月份模式显示 3 列 × 4 行月份名称（一月…十二月），标题显示
  `YYYY年`，当前月份用强调色块标出；单击月份切回日期模式并把当前月份改为该月；
- “今天”只读，始终取系统当前日期，不能配置；
- 月份切换只改辅助窗口自己的年月，不写回主窗口；重新展开时从选中日期（没有则今天）开始；
- 点相邻月份的日期、Esc、点回主窗口、失焦都会收起；选中后主窗口写回 `selected`；
- 滚轮在日历窗口上：日期模式切上一月 / 下一月（上 = 上一月，下 = 下一月，一格一月）；
  月份模式切上一年 / 下一年；
- `<` / `>` 与滚轮一致：日期模式切月、月份模式切年；鼠标移到 `<` / `>` 上显示与选中日期圆形
  同尺寸的 `surface_alt` 圆形高亮；
- 失焦收起同样先看 `GetForegroundWindow()`：前台是主窗口或日历窗口时不收起；
  与 ComboBox 同处一个宿主时，打开一个前先 `close()` 另一个；
- 位置：内容区右侧与按钮右侧对齐，宽度取 `CalendarStyle::width()`；下方放不下时翻到按钮上方，
  上下间隔都是 **8 物理像素**；
- 日历辅助窗口的 `allow_mouse_drag` 始终为 `false`：窗口创建时 `movable = false`，不能用鼠标拖拽
  改变位置。

## 9. self_drawing_panel（自绘面板）

`View::self_drawing_panel(name, SelfDrawingPanelStyle, |panel| …)` 是应用级自绘控件：

- 闭包在每次 `build` 时按面板的**实际尺寸**调用，坐标以面板左上角为原点；
- `panel.rect` / `line` / `circle` / `text` / `text_centered` 直接生成渲染元素，
  `panel.measure` 复用宿主传入的 `measure_text`；
- `panel.region(name, rect)` / `region_shape` 登记局部命中区域，`View` 展开时平移到文档坐标
  并按当前裁剪区裁剪；
- 面板内部裁剪在自身矩形内；缺省填满父容器，需要固定尺寸时用 `set_width` / `set_height`。

日历的整个面板就是用它画的，可作为复合控件里“布局简单、绘制自由”部分的参考。

## 10. QuickColorBox / QuickFontBox（颜色 / 字体复合控件）

`view::QuickColorBox` / `view::QuickFontBox` 是内置辅助窗口的下拉式复合控件：

- `QuickColorBox::new(name)`；`color()` / `set_color(Rgba)`、`use_opacity()` /
  `set_use_opacity(bool)`、`view(view, theme, name)`、`sync(ctx)`、`handle(ctx, event)`、
  `reposition(ctx)`、`close()`；`take_changed()` 读取用户是否改过颜色。
- `QuickFontBox::new(name)`；`selection() -> FontSelection` / `set_selection(FontSelection)`、
  同样的 `view` / `sync` / `handle` / `reposition` / `close` / `take_changed`。
- `QuickColorBox::view` 主按钮左边固定画一个 30pt 实色预览框：连续曲率圆角 8、1 物理像素黑边，
  外框吸附到物理像素，内部填充当前颜色；颜色变化由同一份 `Rgba` 状态驱动。
- 颜色 / 字体的辅助窗口由控件调用 `Context::open_window` 打开；主窗口移动 / 缩放后调
  `reposition`，失焦 / Esc / 关窗时关闭；辅助窗口的 `allow_mouse_drag` 始终为 `false`
  （`movable = false`），不能用鼠标拖拽改变位置。
- `AppLayout` 的 JSON 节点是 `color_box` / `font_box`，应用不需要自己注册 `custom`；
  读值用 `color_box_color(name)` / `font_box_selection(name)`，变化事件是
  `LayoutEvent::ColorChanged` / `FontChanged`。

## 10.1 `basket`（篮子，动态控件）

`view::BasketStyle` + `View::basket(style, geometry)` 只负责画外观（圆角矩形填充、实线 / 虚线圆角边框、
居中提示文字），并把控件窗口矩形写入共享的 `Rc<Cell<Rect>>` 供 `AppLayout` 做拖放命中：

- 填充色、边框色 / 宽度 / 是否虚线、文字 / 颜色 / 字体（`BasketFont`）都来自样式；`enabled == false`
  时整体按亮度转灰并压到一半透明度。
- 实线边框复用 `ring_path`（连续曲率圆角）；虚线沿圆角矩形周长按约 6 物理像素实线 + 4 物理像素空白
  切成 `Element::Line` 小段。
- 文件占用、唯一标识符、读写、方法、属性与事件见 [`basket.md`](basket.md)；`AppLayout` 的 JSON
  节点是 `basket`，不需要应用注册 `custom`。

## 10.2 `loading_bar`（加载条，静态控件）

`View::loading_bar(style: LoadingBarStyle, value: u8)` 是静态叶子控件（`NodeKind::Control`，缺省
180 × 6 点，可用 `set_width` / `set_height` 覆盖），只用两个胶囊圆角矩形画轨道与滑块，外观沿用水平
滚动条规格（`SCROLLBAR_THICKNESS` / `SCROLLBAR_TRACK_COLOR` / `SCROLLBAR_THUMB_COLOR`，圆角为高度一半）。
不写命中区域，不进入焦点顺序，也不响应鼠标与键盘。

- `LoadingBarStyle::Progress`（缺省）：滑块左端与轨道左端对齐，宽度 = 轨道宽 × `value / 100`；
  `value == 0` 时只画轨道，`value >= 100` 时铺满整条轨道。
- `LoadingBarStyle::Bounce`：固定滑块宽 = `max(轨道宽 × 0.25, 高度 × 1.5)` 且不超过轨道宽；
  `value < 100` 时按 1 秒单程做 0 → 1 → 0 的线性往返，`Document.animating` 为 true；
  `value == 100` 时停成铺满轨道，不再请求重绘。
- 外观与进度由调用方每帧传入，不保存控件状态；同一线程的往返加载条共享相位。
  `AppLayout` 里对应 JSON 节点 `loading_bar`（字段 `style` / `value`，均可绑定，`value` 超过 100 夹到 100），
  详见 [`app-layout.md`](app-layout.md) §3.14。

## 11. 主题

`view::Theme` 目前只有 `Theme::default()`；颜色字段包括
`background` / `surface` / `surface_alt` / `border` / `text` / `muted` / `accent` /
`accent_text` / `button_background_color` / `button_border` / `button_text_color` /
`button_text_color_hovered` / `danger` / `warning` / `card` / `divider`。
派生这些控件的样式：

| 方法 | 说明 |
|---|---|
| `button()` | `button_background_color` 填充、`button_border` 边框（`a == 0` 不画）、`button_text_color` 文字；悬停填充 `accent`、文字 `button_text_color_hovered`、边框不变 |
| `radio_button()` | 强调色边框 / 填充，`surface_alt` 底色，直径 18 |
| `check_box()` | 强调色边框 / 填充，`surface_alt` 空白，`accent_text` 对勾 |
| `switch()` | `SwitchStyle::new(accent, surface_alt)` |
| `numeric_slide_rail()` | `border` 滑槽，`accent` 滑块，宽度 120 |
| `drop_down_button()` | `surface_alt` 背景，`text` 文字，`muted` 箭头 |

换主题 = 换一本 `Theme`（目前只有浅色）再重建一帧，控件样式跟着走；动画状态按控件名保留。
