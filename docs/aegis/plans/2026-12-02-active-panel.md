# ActivePanel 实现计划

日期：2026-12-02
状态：已实现（v1 + 第二轮补齐）。第二轮加入内容滚动、缩放光标、窗口与其他面板边缘吸附、
左右 / 顶部停靠、键盘移动缩放、可见性 / 动态增删 / 标题绑定，以及嵌套 ActivePanel
（画在父面板内容区里）。标题栏关闭按钮已按需求取消。`cargo test --workspace --locked`、clippy、release demo 构建通过，
真机交互核对待补截图。

## 目标

实现主窗口内的 `active_panel` 子页面容器：

- 加载外部 JSON 子页面；
- 每个面板持有**独立的 AppLayout 实例**；
- 标题栏拖动移动、四边 / 四角调大小；
- 收缩为 64 × 28、半径 12、连续曲率的小胶囊，再展开恢复之前的宽高；
- 面板与胶囊始终位于当前窗口最顶层，遮挡普通控件；
- 第二轮：内容滚动、缩放光标、边缘吸附、左右 / 顶部停靠、键盘移动缩放、
  可见性 / 动态增删 / 标题绑定、嵌套面板、层级持久化与缩放动画。

## 非目标

- ~~嵌套 ActivePanel 的实际渲染~~（第二轮已实现，嵌套面板限制在父面板内容区）；
- ~~面板内容滚动~~（第二轮已实现）；
- ~~自定义缩放光标~~（第二轮已实现）；
- ~~面板吸附~~（第二轮已实现窗口 / 面板边缘吸附）；面板阴影已按需求取消；
- ~~键盘移动 / 缩放~~（第二轮已实现）；
- ~~吸附到其他面板、半屏停靠~~（第二轮已实现）；
- 面板高度按内容自动撑开：**明确不做**，内容溢出走面板内滚动。

## 架构

### 子页面实例

`ActivePanelState` 持有 `Box<AppLayout>`：

- 子页面有自己的 `page`、`LayoutState`、`bindings`；
- 子页面 `window` 忽略；
- 子页面控件名、radio group、显式 list action、custom 名统一加 `"{panel}/"` 前缀；
- 子 AppLayout 的公开 API 接受本地名字，内部自动加自己的前缀；
- 子页面事件交给应用时使用带前缀的名字；
- `{{...}}` 数据绑定共享外层同一份 `data`；
- 父布局 `sync` / `handle` / `take_events` / `popup_open` 递归到子实例；
- 父布局提供 `subpage(name)` / `subpage_mut(name)`；
- custom 构建器注册表改成 `Rc<RefCell<HashMap<...>>>`，父子实例共享；子页面 custom 名字带前缀。

### 顶层覆盖层

- `active_panel` 必须是页面根的直接子节点；
- 构建时先从普通页面树中抽出来，在普通内容之后构建一个全窗口绝对定位覆盖层；
- 面板坐标相对窗口内容区，不受页面根 padding 影响；
- 覆盖层透明、无自己的命中区域；面板表面登记命中区域挡住下层控件，子页面控件区域在表面之后登记，优先响应；
- 面板按 `panel_order` 绘制，指针按下时移到末尾（置顶）；
- 胶囊也在覆盖层里。

### 视觉

- 展开面板：圆角背景、顶部 32 点标题栏、标题 + 右侧收缩箭头；
- 收缩胶囊：64 × 28，圆角半径 12，复用 checkbox 的连续曲率 `squircle_path`；
- 胶囊标题超长省略，保留展开箭头；
- 内容区用新的裁剪容器，裁剪到面板内容矩形；不滚动。

### 交互

- 展开：标题栏空白处拖动；四边 / 四角 6 / 10 点命中区调大小；最小 / 最大尺寸来自 JSON；夹在窗口内；
- 收缩：整块胶囊可拖动；按下后移动 < 3 点视为点击并展开；
- 展开恢复收缩前保存的宽高，位置用胶囊当前左上角并夹紧；
- 窗口 `Resized` 时重新夹紧；
- 拖动 / 缩放结束、展开 / 收缩时发一次 `LayoutEvent::ActivePanelChanged`。

## 契约

```json
{
  "type": "active_panel",
  "name": "settings",
  "title": "设置",
  "src": "settings.json",
  "x": 40,
  "y": 60,
  "width": 420,
  "height": 300,
  "min_width": 160,
  "min_height": 80,
  "max_width": 800,
  "max_height": 600,
  "collapsed": false
}
```

- `title` 省略时用子页面 `window.title`，再退回 `name`；
- `src` 相对当前布局文件；`AppLayout::load` 记录基准目录；
- `AppLayout::parse` 从字符串加载时遇到 `active_panel` 报错，要求使用 `load`；
- v1 嵌套 `active_panel` 返回明确“暂未实现”错误；
- 缺文件、非法子页面 JSON、重名、`min > max`、负数尺寸都失败。

## 基线 / 权威文档

- `BasicRules.md`：新增顶层规则；
- `docs/design/container.md`：子页面容器；更新 ActivePanel；
- `docs/design/app-layout.md`：新增 `active_panel` 节点；
- `docs/design/ui-layout.md`：绝对定位语义；
- `docs/design/app-host.md`：窗口事件 / 辅助窗口行为参考。

## 兼容边界

- 现有 `panel` / `scrollable_page` / `list_box` / ComboBox / CalendarBox 行为不变；
- 现有 `AppLayout::parse` 不包含 `active_panel` 时行为不变；
- `AppLayout.custom` 类型变化是内部 API 变化；`register_custom` 签名不变；
- 通用 `subpage_container` 节点仍然不实现；ActivePanel 是具体子页面容器。

## TDD Route

- mode: auto
- decision: strict（解析 / 前缀 / 嵌套实例 / 几何夹紧 / 公开 API 是行为与契约变更）
- visual chrome / interaction wiring: light（构建 + demo 截图验证）
- authority: 本计划；无用户显式 TDD 请求，按 auto 规则选择 strict。
- verification: `cargo test -p cloud-ui`、`cargo test --workspace --locked`、`cargo clippy --workspace --all-targets -- -D warnings`、demo 真机操作。

## 任务

### 任务 1：View 基础设施

文件：

- `crates/cloud-ui/src/view/mod.rs`
- `crates/cloud-ui/src/view/active_panel.rs`（新）
- `crates/cloud-ui/src/lib.rs`

内容：

- 增加绝对定位设置（position / insets）和根级覆盖层 API；
- 增加无滚动裁剪容器 `Widget::Clip`，传播子元素 / 文本编辑 placement 的 clip；
- 增加 `View::active_panel`：绝对定位、面板背景、标题栏、收缩箭头、胶囊、表面命中区域、内容 closure；
- 复用 `squircle_path` 画 64 × 28 / radius 12 胶囊；
- 表面区域先登记，子内容区域后登记；
- 单元测试：裁剪容器、绝对定位、胶囊路径尺寸、表面区域顺序。

验证：`cargo test -p cloud-ui view::`。

### 任务 2：子页面 AppLayout 实例

文件：

- `crates/cloud-ui/src/app_layout.rs`

内容：

- `custom` 改为共享注册表；
- 增加子页面加载、base 目录、前缀命名、绑定 / 状态收集、API 自动限定；
- 增加 `ActivePanelSpec` / `ActivePanelState`，嵌套 `Box<AppLayout>`；
- 父布局递归 `sync` / `handle` / `take_events` / `popup_open` / 校验 / Drop；
- `subpage` / `subpage_mut`；
- 单元测试：前缀、重复名、缺文件、嵌套面板报错、min/max、共享 data 校验。

验证：`cargo test -p cloud-ui app_layout::`。

### 任务 3：节点解析与覆盖层构建

文件：

- `crates/cloud-ui/src/app_layout.rs`
- `crates/cloud-ui/src/view/active_panel.rs`

内容：

- 解析 `active_panel`，只允许页面根直接子节点；
- 构建普通页面后构建覆盖层，按 `panel_order` 放置面板；
- 面板 chrome + 子页面内容，内容裁剪；
- 面板表面区域挡住下层控件；
- 子页面控件事件名带前缀。

验证：解析测试 + `apps/activepanel` 空壳 demo 构建。

### 任务 4：交互、状态与 API

文件：

- `crates/cloud-ui/src/app_layout.rs`
- `crates/cloud-ui/src/view/active_panel.rs`

内容：

- 拖动、四边 / 四角缩放、点击 / 拖动阈值、收缩 / 展开；
- 窗口内容区夹紧、窗口 `Resized` 重新夹紧；
- 面板置顶（按下移到 `panel_order` 末尾）；
- `LayoutEvent::ActivePanelChanged`；
- `active_panel_rect` / `set_active_panel_rect` / `active_panel_collapsed` / `set_active_panel_collapsed`；
- 纯几何函数测试：夹紧、缩放、最小 / 最大、恢复尺寸。

验证：几何单元测试 + 真机拖拽 / 缩放 / 收缩。

### 任务 5：activepanel demo

文件：

- `apps/activepanel/Cargo.toml`（新）
- `apps/activepanel/src/main.rs`（新）
- `apps/activepanel/src/app.rs`（新）
- `apps/activepanel/src/app.json`（新）
- `apps/activepanel/src/subpage.json`（新）
- `Cargo.toml`（workspace member）
- `README.md`（apps 目录说明）

内容：

- 主页面 + 一个外部子页面；
- 子页面放标签、按钮、编辑框、列表，验证前缀事件与共享 data；
- 放两个面板验证置顶 / 独立作用域；
- 拖动、四边 / 四角缩放、收缩 / 展开、窗口缩小时夹紧；
- 截图核对胶囊尺寸 / 连续曲率 / 顶层遮挡。

验证：release 构建 + 真机操作。

### 任务 6：文档与规则

文件：

- `BasicRules.md`
- `docs/design/container.md`
- `docs/design/app-layout.md`
- `apps/activepanel/README.md`

内容：

- 顶层规则：ActivePanel 展开面板与胶囊始终在窗口最顶层，遮挡普通控件；
- ActivePanel JSON 契约、子页面前缀、API、事件；
- v1 非目标；
- 全 workspace 测试 / clippy。

## 验证

- `cargo test -p cloud-ui --locked`
- `cargo test --workspace --locked`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo fmt --all --check`
- `apps/activepanel` release 真机操作截图

实现偏差 / 补充：

- 增加 `AppLayout::parse_with_sources(text, &[(src, text)])`，让 `include_str!` 的 demo / 测试
  也能走真实子页面加载路径；`parse` 仍拒绝 `active_panel`。
- `Widget::Clip` 在文档里落成 `SelfDrawingPanel { clip: true }`，文本宿主 clip 依赖它；
  完全落在裁剪区外的子元素直接不发射，避免退化成“不裁剪”。
- 文本编辑宿主是独立子窗口，`View` 记录面板矩形作为 `host_occluders`：被更高层浮层盖住的
  宿主整块不发射；面板内容里的宿主按面板序号豁免自己的浮层、但会被更高层面板隐藏。

第二轮补充：

- 内容区改为 `scrollable_page`，滚轮 / 滚动条由窗口壳直接处理；面板尺寸不变。
- 面板与胶囊共用 `draw_border` 圆角环；阴影已按需求取消，不画外扩阴影。
- 主窗口壳新增 `CursorKind` / `Context::set_cursor`；`AppLayout` 在指针移到面板边缘时自动设置。
- 拖动时距窗口 / 其他面板边缘 12 点内吸附；只有另一面板在垂直 / 水平方向接近时才用它的边吸附。
  释放点靠近左右边缘停靠半屏、靠近顶部铺满内容区；拖动距离不足 24 点不触发停靠。
- 方向键移动、Shift 加速、Ctrl + 方向键缩放；聚焦面板在按下时记录。
- `title` 参与 `{{...}}` 收集与校验；标题栏关闭按钮已取消；
  `add_active_panel` / `remove_active_panel` / `set_active_panel_visible` 提供运行时管理。
- 嵌套面板：子页面里的 `active_panel` 用 `View::local_overlay_layer` 画在父内容区，
  随父内容裁剪 / 滚动；指针事件按“父内容原点 - 滚动偏移”逐层平移；
  `qualified` 避免重复加前缀，嵌套面板的公开 API 仍接受本地名字。
- 停靠 / 收缩 / 展开走 160ms 视觉插值，逻辑 rect 立即更新；展开时 `content_ready=false`，
  只画外框，动画结束后再构建内容并做 140ms 淡入；拖动与拖角缩放保持跟手。
- `PanelLayoutSnapshot`（order + panels + 递归 subpages）支持 `serde`；
  `panel_snapshot` / `apply_panel_snapshot` 由应用决定落盘位置；层级变化发
  `ActivePanelLayerChanged`。demo 保存到 `%APPDATA%\CloudUI\activepanel-panels.json`。

## 风险 / 延后

- 嵌套面板限制在父面板内容区内，不能像根面板那样提升到窗口顶层；
- 圆角内容裁剪是矩形裁剪，底部圆角可能被内容背景盖住；
- 文本编辑宿主的 clip 依赖裁剪容器的 placement clip 传播；
- 面板置顶改变绘制顺序，命中区域顺序必须同步；
- 面板高度按内容自动撑开是**明确非目标**：面板尺寸由用户 / 初始 JSON 决定，内容溢出统一走面板内滚动。
