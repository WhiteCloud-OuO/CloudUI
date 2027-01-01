# cloud-ui 独立应用（2026-11-29）

本文描述 `cloud-ui` 作为 **Windows 专用应用 UI 层** 的当前形态：它负责窗口、布局、控件、命中测试、文本编辑与贴图，不依赖输入法运行时，也不依赖 Lua 脚本运行时。

## 分层

```text
cloud-ui-core     页面树 + measure / arrange / flex / grid
cloud-ui-types    与平台无关的 UI 数据类型（LayoutMode、ThemeFile 等）
cloud-ui-render   Document -> 位图（字体、主题、SVG、图片、面板、文本列表）
cloud-ui          Windows 窗口壳：app / view / dialog / painter / text_tsf / text_field /
                  layered / mask / auxiliary_window_template / app_layout
apps/cloud-ui-demo 独立应用示例 + Inno Setup 安装包
```

`cloud-ui` 只依赖 `cloud-ui-core` / `cloud-ui-types` / `cloud-ui-render`；不依赖 `cloudime-platform`、`cloudime-script` 或任何 IME / Server crate。

## 应用入口

`run_native(WindowOptions, app)` 在 UI 线程上建窗口并跑消息循环：

- `Application`：`update(&mut Context)` + `view(&Context) -> Document`；
- `Context`：事件、客户区尺寸、DPI、`request_redraw`、`close`、`hwnd`、窗口位置与移动（绝对 / 相对 / 锚定其它窗口）、`region_screen_rect(name)`、`shadow_margin()`、`set_no_activate(bool)`；
- `AppEvent`：尺寸 / 移动 / 鼠标 / 滚轮 / 键盘 / 字符 / 焦点 / 文本编辑 / 托盘 / 各控件事件；
- `WindowOptions`：尺寸、首帧可见界面位置（`position`，不含阴影白边）、位置记忆文件（`remember_position`）、每一维的最小尺寸（缺省用创建时的宽 / 高）、窗口按钮显示开关、缩放开关、`top_most`、`movable`、阴影、圆角、自绘标题栏高度、托盘、蒙版、`RenderSettings`。

每个窗口一份 `AppWindow`，按 HWND 存在线程本地表里；`Context::open_window` 可以再开一个普通窗口，共用同一个消息循环。

## 控件层

`View` 用 `column` / `row` / `panel` / `scrollable_page` / `title_bar` / `label` / `text_block` / `button` / `list_box` / `text_list` / `self_drawn_text_edit` / `self_drawing_panel` 搭页面，`build` 后转成 `Document`，按钮 / 控件同时写 `Document.regions`。

`text_edit` / `text_box` 由 `AppLayout` 的 JSON 节点生成自绘编辑器；独立窗口用 `TextEditField`。

新增控件集中在：

- `radio_button`（单选按钮，group / index / value / enabled，80ms 填充动画）；
- `check_box`（复选框，连续曲率圆角、对勾、80ms 填充 / 对勾动画）；
- `switch`（开关，240ms 填充淡入淡出 + ease-out 滑块平移）；
- `numeric_slide_rail`（数值滑轨，i64 值域、只有滑块有命中区域）；
- `loading_bar`（静态加载条，`progress` / `bounce` 两种滑块外观，无命中区域与焦点）；
- `drop_down_button`（下拉式按钮，标签 / 自绘编辑文字区、展开箭头）；
- `self_drawing_panel`（自绘面板，按实际尺寸生成元素与局部命中区域）。

属性、绘制、事件、`self_drawing_panel` 与“下拉式列表”/“日期选择”复合控件的实现原理见
[view-controls.md](view-controls.md)。

`View::build` 返回的 `Document.animating` 为 true 时，窗口壳用 16ms `SetTimer` 持续重绘，动画结束自动停。

## 窗口与贴图

- 所有窗口统一为 `WS_POPUP | WS_EX_LAYERED`，四周按 `Shadow::panel().margin()` 留透明边，`UpdateLayeredWindow` 整块贴图；隐藏区域 `WM_NCHITTEST` 返回 `HTTRANSPARENT`；
- `shadow` / `corner_radius` 控制阴影和可见圆角；
- `caption_height` 决定自绘标题栏拖动区；`TitleBar` 提供最小化 / 最大化 / 关闭按钮，
  显示哪些按钮由 `show_minimize` / `show_maximize` / `show_close` 控制，按钮由窗口壳自动执行，应用不用处理 `RegionClicked`；
- `WindowOptions::movable = false` 时 `WM_NCHITTEST` 不返回 `HTCAPTION`，并吞掉 `WM_SYSCOMMAND` 的 `SC_MOVE`，用来做不可拖动的弹出列表；
- `allow_resize = true` 时补 `WS_THICKFRAME` 并用 `WM_NCCALCSIZE` 清零非客户区，四边 / 四角 `WM_NCHITTEST` 返回缩放命中码；`false` 时吞掉 `SC_SIZE`；
- `mask`（`WindowMask`）是一块跟住客户区的分层蒙版窗，用于调暗 / 屏蔽下层；
- `WM_MOVE` 派 `AppEvent::Moved`，供辅助窗口按 `region_screen_rect` 重新锚定。

## 文本编辑

文本编辑全部自绘：`cloud-ui-text::Editor` 保存文本 / 光标 / 选区，`view::text_edit` 把文字、选区、插入符画进 `Document`。`AppLayout` 负责 JSON `text_edit` / `text_box` 与可编辑下拉按钮的焦点、键鼠与 IME；独立窗口用 `TextEditField`。

单行 / 多行、数字模式与 IME 行为见 [`self-drawn-text-edit.md`](self-drawn-text-edit.md)。窗口壳只保留 TSF 线程管理器与文本存储，不再创建 windowless RichEdit 宿主。

## 对话框与辅助窗口

- 内置对话框：`MessageDialog`、`TextInputDialog`、`TextListDialog`，都是类 + 同步 `show()`；
- 文件打开 / 保存对话框当前**不内置**：设置程序暂时使用系统 `IFileOpenDialog` / `IFileSaveDialog`。自绘方案见 [`self-drawn-file-dialog.md`](self-drawn-file-dialog.md)，尚未实现。
- 对话框 / 辅助窗口共用 `AuxiliaryWindowTemplate`，所有权、焦点、模态、拖拽、蒙版由模板管理；
- `auxiliary` 资产模型、`independent_window_template` 的资产 / 焦点桥接保留通用部分；本仓库没有 IME 的键位映射 / 候选窗资产；
- 辅助窗口可以 `Asset::set_document` 换内容，也可以 `Asset::set_key_map` / `set_symbol_key_map` 画
  `cloud_ui_render::KeyMapLayout`（键位映射参考 / 符号窗口；`cloudime-platform` 等方案类型由调用方在
  自己的仓库里适配，本仓库不依赖平台）；也可以作为下拉式列表的独立列表窗口（见 `view-controls.md`）。

## 应用布局

`app_layout` 把 JSON 布局转成 `View` 控件树。基本规则是：应用界面设计尽可能写在 JSON 文件里，Rust 只保留状态、事件与交互逻辑；只有库内部控件测试、渲染 / 画布级原型可以直接用 Rust 搭 `View`。当前覆盖基础控件、`list_box`、`scrollable_page`、`combo_box`、`calendar_box` 与 `table`；复合控件的滚动 / 选中 / 展开状态由 `AppLayout` 持有，ComboBox / CalendarBox 的辅助窗口布局由控件内置，页面 JSON 不描述弹窗布局。应用每帧调用 `AppLayout::update`；绑定默认严格，未知字段、缺失绑定、类型错误和状态控件重名都会报错。格式与当前支持的节点见 [`app-layout.md`](app-layout.md)。

## 应用后端组织

推荐把后端事件按控件拆分，而不是把所有业务写进一个巨大的 `match event`：

- `Application::update` 先调用一次 `AppLayout::update(ctx)`；返回值是该帧的 `LayoutEvent`；
- 每个控件一个独立处理函数，例如 `on_click_button` / `on_theme_button` / `on_dropdown_edit`；
- 同一控件的多个事件放在该函数内部处理；没有需要响应的事件不必写空分支；
- 指针、窗口移动、Esc、托盘这类全局事件单独成函数；
- 顶层只做路由：依次调用各控件处理函数，不承担具体业务分支；
- 事件处理函数可以是普通方法；是否用宏、怎么路由属于应用侧实现，不影响 `AppLayout` 的 API。

`Application::view` 仍然只准备数据并调用 `AppLayout::build`，不参与事件分发。

## 示例与安装包

`apps/cloud-ui-demo` 是最小回归示例：

```bash
cargo run --release -p cloud-ui-demo
```

它覆盖控件、列表盒、文本列表、文本编辑、对话框、托盘、蒙版、子窗口、下拉式列表等；主窗口布局在
`src/demo.json`、P0 窗口在 `src/p0.json`、子窗口在 `src/child.json`，对应后端是同名 `.rs`，
`main.rs` 只做入口与托盘选项。后端按控件拆成独立的事件处理函数，`src/macros.rs` 是示例级宏，
不是库 API。示例使用本地宏减少路由样板，宏不是 `cloud-ui` 公共 API，可按同样结构自行实现。
主窗口顶部“P0 控件”打开独立测试窗口，覆盖尺寸 API、text_block、表格、ComboBox、text_type 数值输入、
CalendarBox 与自绘面板；`apps/cloud-ui-demo/installer/` 是 Inno Setup 打包参考，和任何输入法安装包完全分开。

`apps/quickfontbox` 是 `font_box` JSON 节点 demo：主页面在 `app.json`，后端在 `app.rs`；
控件与内置字体辅助窗口由 `cloud-ui` 的 `QuickFontBox` 提供。

```bash
cargo run --release -p quickfontbox
```

`apps/calendarbox` 是 CalendarBox 复合控件 demo：主页面在 `app.json`，后端在 `app.rs`，
覆盖日期 / 月份模式切换、JSON 初始 `month_mode` 与外部 `set_calendar_month_mode`。

```bash
cargo run --release -p calendarbox
```

`apps/quickcolorbox` 是 `color_box` JSON 节点 demo：主页面在 `app.json`，后端在 `app.rs`；
控件与内置调色辅助窗口由 `cloud-ui` 的 `QuickColorBox` 提供。

```bash
cargo run --release -p quickcolorbox
```

## 边界

- 本文档和 `cloud-ui` 只描述通用 Windows 应用 UI；
- 不包含输入法候选窗 / 状态条 / 键位映射 / TSF / 输入方案等业务；
- 不包含 Lua 脚本窗口；脚本相关能力不在本仓库；
- 需要输入法能力的宿主应把 IME 逻辑放在自己的仓库，复用这里通用的窗口 / 布局 / 渲染 / 控件层。
