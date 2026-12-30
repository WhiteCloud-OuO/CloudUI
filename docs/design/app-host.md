# 独立应用宿主（application host）

## 0. 定位

`cloud-ui` 是 **Windows 专用的自绘 UI 库**，不引入 macOS / Linux 后端。它可以直接承载普通 exe：
一块自绘窗口 + 一个 `Application`，不依赖任何宿主产品。

本文只描述库本身的契约；产品逻辑、配置、数据与业务交互属于产品仓库。
代码路径按本仓库约定写 `cloudui::`，当前实现位于 `cloud-ui` crate，模块名一致。

## 1. 分层

```text
cloud-ui-core    页面树、布局、尺寸（无 Windows 依赖）
渲染器            Document -> 位图（字体、主题、SVG、图片）
cloud-ui         窗口壳、消息循环、Painter、输入、命中、自绘文本
  ├─ app/         普通应用窗口宿主
  ├─ view/        控件树 + Theme
  ├─ text_tsf/    TSF 线程管理器与自绘文本存储
  ├─ text_field/  独立窗口里的自绘文本输入状态
  ├─ layered/     分层窗口贴图
  ├─ auxiliary/   辅助窗口 / 资产 / 焦点
  └─ dialog/      内置对话框（消息 / 文本输入）
```

`cloud-ui` 默认特性为空；可选特性由产品显式打开。独立 exe 不要求额外运行时。

## 2. 入口与对象

```rust
pub fn run_native(options: WindowOptions, app: impl Application) -> Result<()>;

pub trait Application {
    fn update(&mut self, ctx: &mut Context);
    fn view(&mut self, ctx: &Context) -> Document;
}
```

- `update`：消费这一帧之前累积的事件；应用在这里改自己的状态、开关窗口、打开对话框。
- `view`：按当前状态生成一份声明式 `Document`；`cloud-ui` 负责渲染、命中与焦点，不持有应用数据。
- 两者都在 UI 线程上调用，`Application` 不要求 `Send`。

### 2.1 `WindowOptions`

| 字段 | 缺省 | 意思 |
|---|---|---|
| `title` | `"Cloud UI"` | 窗口标题（自绘标题栏与托盘提示缺省也用它） |
| `icon` | `None` | 窗口 / 任务栏图标：`WindowIcon::Resource(id)` 取当前 exe 的图标资源，`File(path)` 读 `.ico`，`Bytes(ico)` 读内嵌字节；`None` 不主动设置 |
| `size` | `(800, 600)` | 初始客户区尺寸（点） |
| `position` | `None` | 初始**可见界面**（客户区，不含阴影白边）左上角（物理像素，相对虚拟桌面）；`None` = 所在工作区居中。在首次 `ShowWindow` 前生效，不会先居中再跳 |
| `remember_position` | `None` | 位置记忆文件路径；`Some` 时启动读取上次位置（`position` 为 `None` 时），拖动结束 / 窗口销毁时写回。存的是可见界面坐标；旧坐标不在任何显示器上时自动忽略 |
| `minimum_width` / `minimum_height` | `None` | 最小客户区宽 / 高（点）；`None` = 用创建时的 `size` 对应维度，创建尺寸不会小于最小值 |
| `opacity` | `1.0` | 初始不透明度（0.0 - 1.0）；创建后可用 `WindowId::set_opacity` 修改 |
| `use_window_animation` | `false` | 是否启用窗口高度动画：出现时客户区高度从 1 点长到目标高度；关闭（标题栏 `×`、Alt+F4、`ctx.close()`）时先从当前高度缩到 1 点再销毁 |
| `window_animation_time` | `220` | 高度动画时长（毫秒，≥ 1），出现与收起共用 |
| `show_close` | `true` | 是否显示标题栏关闭按钮 |
| `show_maximize` | `true` | 是否显示标题栏最大化 / 还原按钮 |
| `show_minimize` | `true` | 是否显示标题栏最小化按钮 |
| `allow_resize` | `false` | 是否允许鼠标拖拽窗口边缘改变尺寸 |
| `top_most` | `false` | 置顶 |
| `no_activate` | `false` | 创建时不抢焦点（`WS_EX_NOACTIVATE` + 点击不激活）；工具面板可用 `Context::set_no_activate` 临时切换 |
| `movable` | `true` | 是否允许用户拖动窗口；`false` 时忽略标题栏拖动与系统菜单移动 |
| `shadow` | `true` | 是否在内容四周画阴影白边 |
| `corner_radius` | `8.0` | 窗口圆角（点），同时写进主题 |
| `caption_height` | `None` | 自绘标题栏的拖动区高度（点） |
| `tray` | `None` | 创建时注册的通知区域图标与菜单 |
| `mask` | `None` | 窗口蒙版的初始值 |
| `render_settings` | 库缺省 | 字体、主题等渲染参数 |

位置记忆的实现是 `cloud_ui::placement`：

- 文件内容只有 `{"x": 120, "y": 80}`，坐标是可见界面（客户区）左上角，不含阴影白边；
- 读写接口是 `placement::load` / `save` / `restore`；
- `restore` 会检查坐标是否还在某台显示器上，拔掉副屏后自动退回 `None`，窗口重新居中；
- 传 `remember_position` 后不需要再手写保存逻辑；想让应用自己控制持久化时，用 `WindowId::position` / `set_position` 直接读写。

### 2.1.1 窗口高度动画

`use_window_animation = true` 时窗口壳负责高度过渡，应用不用改：

- **出现**：窗口按 1 点客户区创建并显示，随后按 `window_animation_time`（ease-out）长到配置的
  `size[1]`；计时从第一帧贴图开始，首个可见帧高度就是 1，看不到整窗闪一下。
- **关闭**：`WM_CLOSE`（标题栏 `×` / Alt+F4）和 `Context::close()` 都先播收起动画（ease-in-out，
  缩到 1 点）再 `DestroyWindow`；动画期间再收到关闭请求会从当前高度重新收起。
- **帧率**：动画由消息循环里的可等待定时器驱动，每 14ms 推进一帧（约 71fps）。不用
  `WM_TIMER`：它按 15.6ms 对齐、还会被系统合并，实测只有 45–64fps；可等待定时器把容差传 0
  不参与合并，动画期间再用 `timeBeginPeriod(1)` 把系统时钟精度提到 1ms。
- 动画期间不重新排版：第一帧按目标高度渲染好，之后只按时间插值裁剪贴图（见下面“动画帧预渲染”）。
- **动画期间不画阴影**：阴影留白照旧（窗口几何不变），但用全透明阴影（`Shadow::invisible()`）出图；
  动画结束后的那一帧恢复 `Shadow::panel()`，阴影才出现。三类对话框与四类下拉复合控件的辅助窗口同样处理。
- **动画期间屏蔽输入**：鼠标 / 键盘 / IME / 光标消息全部吞掉，标题栏按钮与页面控件都点不到；
  系统关闭（Alt+F4）仍可打断动画。
- **动画帧预渲染**：动画开始前按目标高度把整帧渲染一次（含阴影留白、阴影本身透明），动画过程中每帧只从缓存
  位图里按当前高度裁一段贴出去，不再逐帧排版 / 渲染；展开时画面是最终界面自上而下展开，
  收起时同一张缓存帧从下往上收起。动画结束丢弃缓存，恢复带阴影的正常绘制。
- 用户拖拽改变窗口大小后，新高度会作为下次出现动画的目标；最大化时不播动画。
- 缺省 `false`，行为与之前一致（窗口直接以目标尺寸出现、关闭立即销毁）。

### 2.1.2 关闭透明淡出

不需要高度动画的窗口（例如设置页的“下载其他词典”）可以在 `update` 里调 `ctx.set_close_fade(true)`：
关闭时窗口壳在 220ms 内把不透明度从当前值线性淡到 0，再销毁窗口。标题栏 `×`、`Context::close()` 与
Alt+F4 都走同一条路；淡出期间再收到关闭请求不会重新开始。出现时的淡入由应用自己用
`ctx.set_opacity` 逐帧推进，和 `WindowOptions::opacity = 0.0` 配合；这条路径不改窗口高度。

### 2.2 `Context`

`Context` 是 `update` / `view` 期间能碰的那点东西：

- `size()` / `dpi()` / `is_maximized()`、`measure_text(text, slot, size)`；
- `window_id()` / `position()` / `set_position((x, y))` / `move_by((dx, dy))` / `set_position_relative_to(&target, anchor, offset)`：当前窗口 id、可见界面位置（物理像素）与三种移动方式；
- `load_font_family(family)`：按字族名加载系统字体文件（字体预览用，已加载 / 不可用返回 `bool`）；
- `shadow_margin()`：内容区四周的阴影留白（物理像素）；
- `region_screen_rect(name)`：上一帧某个区域在屏幕上的矩形（物理像素），辅助窗口定位用；
- `request_redraw()`、`close()`、`minimize()`、`toggle_maximize()`；
- `show()` / `hide()`（托盘“显示 / 隐藏”用）；`set_no_activate(bool)`（临时去掉 / 恢复 `WS_EX_NOACTIVATE`）；
- `set_mask(Option<WindowMask>)`；
- `set_opacity(0.0 - 1.0)`：应用自己逐帧淡入 / 淡出；`set_close_fade(true)`：关闭时由窗口壳做 220ms 透明淡出；
- `dispatcher()` / `take_user_events()` / `post(value)`：后台任务投递，见 2.2.1；
- `open_window(WindowOptions, app) -> Option<WindowId>`。

窗口命令（最小化 / 最大化 / 关闭 / 显示 / 隐藏）只排队，等当前 `WM_PAINT` 的借用结束后再执行；
否则 `ShowWindow` 会同步发 `WM_SIZE`，重入窗口状态。

#### 2.2.1 后台任务投递

后台线程不能碰 `Context` / `View` / `AppLayout`，只拿 `Context::dispatcher()` 返回的
`Dispatcher`（`Clone + Send + Sync`）：

```rust
let worker = ctx.dispatcher();
std::thread::spawn(move || {
    let result = expensive_work();
    worker.post(MyMessage(result)); // 任意 `Send + 'static` 类型
});
```

`post` 把值放进窗口级队列，并用 `WM_APP + 0x52` 唤醒 UI 线程；下一帧
`Application::update` 通过 `ctx.take_user_events()` 取走：

```rust
for event in ctx.take_user_events() {
    if let Some(message) = event.downcast_ref::<MyMessage>() {
        // 在 UI 线程处理结果
    }
}
```

- `UserEvent` 支持 `downcast_ref` / `downcast_mut` / `into_inner`；
- 窗口销毁后 `Dispatcher::post` 直接丢弃事件，不会 panic；
- `Context::post(value)` 是 `ctx.dispatcher().post(value)` 的快捷方式。

### 2.3 `AppEvent`

| 事件 | 意思 |
|---|---|
| `Resized { width, height }` | 客户区尺寸变化（点） |
| `Moved` | 窗口在屏幕上移动了；辅助窗口重新锚定用 |
| `MouseMoved { x, y }` / `MouseLeft` | 指针移动 / 离开客户区 |
| `MouseButton { button, pressed, x, y }` | 左 / 右 / 中键按下或抬起 |
| `RegionClicked(name)` | 左键在 `View` 的区域里触发；普通按钮按下并松开，单选 / 复选 / 开关 / 下拉按钮按下即派 |
| `RadioButtonChanged { name, group, value }` | 原来未选中的单选按钮被按下 |
| `ButtonSlideRailSelectedIndexChanged { name, selected_index }` | 按钮滑轨选中项被单击，`selected_index` 是 `list` 下标 |
| `ButtonSlideRailWheel { name, delta }` | 滚轮停在按钮滑轨上；`delta < 0` 上一项，`delta > 0` 下一项 |
| `CheckBoxChanged { name, value }` | 复选框被按下，`value` 是取反后的新值 |
| `SwitchChanged { name, value }` | 开关被按下，`value` 是取反后的新值 |
| `SlideRailChanged { name, value }` | 数值滑轨拖动中 / 松开时的 `i64` 新值 |
| `DropDownButtonChanged { name, expanded }` | 下拉按钮非编辑区被按下，`expanded` 是切换后的状态 |
| `MouseWheel { delta }` | 滚轮，已归一为 `1.0` 一格（原始 120 增量在窗口壳里除过） |
| `Key { vk, pressed }` | 虚拟键按下 / 抬起（Win32 键码） |
| `Text(String)` | 字符输入 |
| `Tray(TrayEvent)` | 托盘单击 / 双击 / 右键 / 菜单项 |
| `Focused(bool)` | 窗口获得 / 失去焦点 |
| `FilesDropped { x, y, paths }` | 外部文件被拖放进窗口；`(x, y)` 是内容坐标（点），`paths` 是拖入路径 |

## 3. 无边框分层窗口

所有窗口统一使用 `WS_POPUP | WS_EX_LAYERED`，没有系统标题栏和系统边框：

- 窗口尺寸 = 内容尺寸 + 两侧阴影白边；位图包含白边，`UpdateLayeredWindow` 的目标点是**窗口左上角**，
  传内容区坐标会让窗口每帧往右下漂一个白边宽度；
- 阴影复用渲染器的 `Shadow::panel()`；圆角与窗口背景同一套几何；
- 阴影白边内的 `WM_NCHITTEST` 回 `HTTRANSPARENT`，点到阴影等于点穿；
- 输入坐标统一减去白边再按 DPI 缩放；
- 窗口创建时调用 `DragAcceptFiles(hwnd, true)` 接收拖放文件，并为提权场景放行
  `WM_DROPFILES` / `WM_COPYDATA` / `WM_COPYGLOBALDATA`；`WM_DROPFILES` 取出的客户区坐标同样
  减去白边并按 DPI 换算成内容点，派发 `AppEvent::FilesDropped`；
- 最大化时阴影白边按 0 处理，内容贴满工作区；还原后恢复；
- `allow_resize = true` 时补 `WS_THICKFRAME`，同时 `WM_NCCALCSIZE` 清零非客户区，
  不出现系统边框；`WM_NCHITTEST` 在内容区四边 / 四角（6 点，按 DPI 缩放）返回
  `HTLEFT` / `HTTOP` / `HTTOPRIGHT` 等命中码，由系统完成拖拽缩放；
  `allow_resize = false` 时四边都回 `HTCLIENT`，不会误触缩放。

## 4. 自绘标题栏

`View::title_bar(title, style, maximized, buttons)` 是普通控件，不依赖窗口模板：

- 标题 + 右侧窗口按钮；`TitleBarButtons` 的 `show_minimize` / `show_maximize` / `show_close`
  决定哪些按钮出现在界面上；动作名是 `MINIMIZE_ACTION` / `MAXIMIZE_ACTION` / `CLOSE_ACTION`，
  窗口壳拦截这些保留名字并自动执行最小化 / 最大化切换 / 关闭，应用**不需要**再写
  `RegionClicked` 分支；独立窗口和辅助窗口共用同一窗口壳；
- 最小化 / 最大化 / 还原缺省使用**设备像素字形**：线宽统一为 `round(1.2 × DPI/96)` 个像素，
  不经过 SVG 等比缩放，避免“最小化 2px、最大化 1px”；
- 关闭按钮始终使用 SVG；`currentColor` 跟随主题，其它填充色保持源色；
- 三个按钮各自有独立的悬停背景 / 前景色（`TitleBarStyle` 的
  `minimize_hover_*` / `maximize_hover_*` / `close_hover_*`）；`AppLayout` 的
  `window.*_hover_*_color` 会覆盖主题值，不写就跟随主题；
- 设置 `WindowOptions::caption_height` 后，标题栏高度内**没有命中区域**的地方 `WM_NCHITTEST`
  回 `HTCAPTION`（可拖动、双击最大化 / 还原）；落在 `Document.regions` 上的地方回 `HTCLIENT`，
  按钮才能收到点击；标题栏以下照旧 `HTCLIENT`；
- 标题栏开启（`caption_height` 有值）时按 `show_minimize` / `show_maximize` 补
  `WS_MINIMIZEBOX` / `WS_MAXIMIZEBOX`；`show_maximize = false` 时双击标题栏也不再最大化。

## 5. 多窗口

`Context::open_window` 在同一个 UI 线程上再开一块窗口：

- 线程本地表是 `WINDOWS`（`HWND` → 窗口状态），窗口过程按 `HWND` 找自己那块，不再假设线程上只有一个窗口；
- 每块窗口有自己的 `Application`、`Painter`、`Document`、标题栏和窗口命令；
- `WindowId` 支持 `is_open` / `close` / `focus` / `show` / `hide` / `is_maximized` / `position` / `set_position` /
  `move_by` / `set_position_relative_to`；
  `position` 返回可见界面左上角（物理像素，不含阴影白边），`set_position` 只移动不改尺寸，
  `move_by` 是相对位移，`set_position_relative_to` 锚定另一个窗口；
- `WindowId::set_opacity(0.0 - 1.0)` 设置整块窗口（含阴影）的不透明度并立刻重绘，窗口淡入 / 淡出动画用；
- `WindowId::scroll_by(delta)` 让辅助窗口按格平滑滚自己的竖向滚动条（owner 不能直接碰它的 `AppWindow`）；
- 新窗口先登记，等调用它的那一帧 `WM_PAINT` 借用结束后再统一 `ShowWindow`，避免同步焦点消息重入；
- 最后一个窗口销毁时才退出消息循环。

### 5.2 无初始窗口的宿主线程

`run_native` 先建一块窗口再跑循环；不需要初始窗口的宿主（例如脚本窗口、插件面板）用
`run_host`：

```rust
std::thread::spawn(move || {
    cloud_ui::run_host(
        |wake| ready.send(wake),          // 消息循环启动前拿到唤醒句柄
        |host| {                          // 每次唤醒在宿主线程上执行
            while let Ok(task) = tasks.try_recv() {
                task(host);
            }
        },
    )
});
```

- `HostWake` 可克隆、可跨线程；`wake()` 合并多次唤醒，宿主回调里一次排空队列；
- `AppHost::open_window(options, app)` 在宿主线程上建窗口并显示，不依赖已有的窗口；
- `AppHost::quit()` 退出消息循环；关掉所有窗口**不会退出**，之后仍可在回调里 `open_window`（`run_native` 仍是所有窗口关闭后退出）；
- 回调里可以调用 `WindowId::show` / `hide` / `focus` / `close` 操作已经建出来的窗口。

### 5.1 移动窗口的三种方式

```rust
// 1. 绝对位置（可见界面左上角，物理像素）
ctx.set_position((100, 100));

// 2. 相对位移（从当前可见界面左上角算）
ctx.move_by((0, 40));

// 3. 锚定另一个窗口：目标窗口可见界面左上角 + (16, 16)
let target = WindowTarget::ProcessName("cloudime.exe".to_owned());
ctx.set_position_relative_to(&target, AnchorPoint::TopLeft, (16, 16));
```

`WindowTarget` 支持三种找窗口的方式：

| 变体 | 意思 |
|---|---|
| `Handle(isize)` | 原生 `HWND` 数值；可以用 `WindowTarget::from(window_id)` 把本进程 `WindowId` 转进去 |
| `ProcessId(u32)` | 进程 ID；取该进程第一个可见、无 owner 的顶层窗口 |
| `ProcessName(String)` | 可执行文件名，不区分大小写、可省略 `.exe`、也可写完整路径 |

`AnchorPoint` 决定自身的哪个角 / 中心对齐到目标窗口的同名点：`TopLeft`（缺省）、`TopRight`、
`BottomLeft`、`BottomRight`、`Center`；`offset` 在对齐之后再平移。

- 两边都按**可见界面**计算：本窗口扣掉自绘阴影白边，外部窗口用 DWM 可见边界；
- 目标窗口最小化时按它的正常位置计算，不会用到 `-32000` 这类图标坐标；
- 目标窗口不存在 / 已销毁时返回 `None`，当前窗口不动；
- `WindowTarget::rect()` 可以单独取目标可见界面矩形（`WindowRect`），自己算位置；
- 所有坐标都是物理像素、相对虚拟桌面，不受 DPI 缩放影响。

## 6. 窗口蒙版

窗口蒙版是独立窗口的一项属性，不是控件，也不进 `Document`：

- `WindowMask { color }`：RGB 是蒙版颜色，`a` 是整体不透明度；`WindowMask::dim(0.35)` 是 35% 黑；
- 实现是一块独立的顶层分层窗口（owner = 应用窗口），盖在客户区上方；
- 跟随客户区：`WM_SIZE` / `WM_MOVE` / `WM_DPICHANGED` 重新摆放；无边框时扣掉阴影白边；
  圆角用与窗口背景同一套 `tiny-skia` 几何生成预乘 RGBA 位图，逐像素 `UpdateLayeredWindow` 贴上，
  不用 `SetWindowRgn` 的硬区域，圆角边缘不会漏像素；
- 不参与输入：`WS_EX_TRANSPARENT | WS_EX_NOACTIVATE`，`WM_NCHITTEST` 回 `HTTRANSPARENT`，
  `WM_MOUSEACTIVATE` 回 `MA_NOACTIVATE`；鼠标落到下面的按钮 / 自绘编辑框，键盘焦点不变；
- 隐藏 / 最小化时蒙版一起收起，恢复后下一帧再同步。

## 7. 通知区域（托盘）

`WindowOptions::tray: Option<TrayOptions>` 在窗口创建时注册图标，窗口销毁时摘掉：

- 图标按 `SM_CXSMICON` 取 exe 内嵌的应用图标，取不到退回系统缺省图标；
- `TrayOptions::new(tooltip).menu(vec![TrayMenuItem::new(id, label), …])` 配右键菜单；
  菜单项只有文字，没有分隔线 / 勾选 / 禁用状态；
- 左键单击 / 双击 / 右键 / 菜单项都以 `AppEvent::Tray(TrayEvent)` 交回应用；
- 显示 / 隐藏窗口由应用决定：`Context::show()` / `hide()` 先排队，借用结束后执行；
- 窗口隐藏或最小化时没有 `WM_PAINT`，托盘消息里会当场跑一遍 `Application::update`
  （只跑 update，不渲染），否则菜单里的“显示窗口 / 退出”不会生效；
- 主窗口不在前台时不能作为弹出菜单的 owner（菜单会一弹就收），这时改用离屏 `WS_POPUP` 小窗做 owner，
  弹完把前台还给原窗口；
- 监听 `TaskbarCreated` 广播，Explorer 重启后自动重新注册。

## 8. 控件层与主题

`View` 是控件树：

- 容器分两类：**控件容器**（`panel`、`scrollable_page`）与**子页面容器**（`list_box`，通用 `SubpageContainer` 预留）；
- 控件：`label`、`text_block`（多行；`auto_text_wrapping` 按控件宽度折行，`max_lines` / `ellipsis`
  限制行数与省略号）、`button`、`radio_button`、`check_box`、`switch`、`numeric_slide_rail`、
  `drop_down_button`、`self_drawing_panel`（自绘面板）、`spacer`、`text_edit`、`text_box`，外加整窗 `background`；
- `ComboBox` / `CalendarBox` 的辅助窗口（列表 / 日历）布局由控件内置；应用页面（包括 `AppLayout`
  的 JSON）只声明控件本身，不需要也不应该再定义一份弹窗布局；
- 容器：`column` / `row` / `grid`（列 / 行轨道、跨行跨列、行 / 列独立间距）/ `table`
  （表头 / 数据行 / 分隔线 / 整行内容）/ `panel` / `scrollable_page`；
- `scrollable_page` 的子内容放在**客户区**（Client Area）里：客户区从控件矩形四边内缩
  `client_gap`（缺省 4，与列表盒的 `content_gap` 一致），右侧再让出滚动条宽度 + 2 点内缩；
  子内容裁剪在客户区，滚动时也不会画到客户区与控件边界之间的间隙里；
- `scrollable_page` 的滚轮一格按**最大滚动范围的 10%** 移动（`WHEEL_STEP_RATIO`），
  不按可见行 / 控件数；`list_box` / `text_list` 按行 stride、多行 `text_box` 按 `page/4`；
  这些滚轮目标都走 140 ms ease-out 平滑动画（`SCROLL_ANIMATION`），拖动滚动条仍然即时跟手；
- 滚动条统一规格：厚 6 点、四边内缩 2 点、轨道 / 滑块共用同一组颜色；内容区右侧预留
  滚动条宽度 + 内缩，滚动条不与内容重叠；水平滚动条使用同样规格；
- 滚动条轨道最大长度避开圆角：垂直 = 控件内部高度 - 4 - 圆角半径 × 2，水平 = 控件内部宽度 -
  4 - 圆角半径 × 2；两条滚动条同时出现时再互相让位；
- 滚动条滑块最短长度 = 滚动条厚度 × 1.5，内容再长也不会短于这个长度；
- 布局：`cloud-ui-core` 的 measure-arrange，文字尺寸由 `Painter::measure_text` 提供；
  节点尺寸 / 伸缩用 `set_width` / `set_width_percent` / `set_height` / `set_grow` / `set_shrink` /
  `set_align_self` / `set_min_width` / `set_max_width` 等调整（点；百分比相对父容器内容宽高；
  不换行时 `align_self` 的 Center / End / Stretch 相对容器的交叉轴，而不是最宽的兄弟；
  但只有该轴是 `Fixed` / `Percent`（确定尺寸）时才这样，`Auto` 的行高 / 列宽仍由内容撑开）；
- 输出：`View::build(measure)` 生成 `Document`，按钮 / 列表行同时写入 `Document.regions`；
  有动画时 `Document.animating = true`，窗口壳每 16ms 重绘一帧；
- 主题：`view::Theme` 提供颜色、字号、圆角、按钮高度等，只保留 `Theme::default()` 一套缺省；
  颜色含 `background` / `surface` / `surface_alt` / `border` / `text` / `muted` / `accent` /
  `accent_text` / `button_background_color` / `button_border` / `button_text_color` /
  `button_text_color_hovered` / `danger` / `warning` / `card` / `divider`；
  派生 `title()` / `label()` / `muted()` / `button()` / `radio_button()` / `check_box()` /
  `switch()` / `numeric_slide_rail()` / `drop_down_button()` / `panel()` / `list_box(h)` /
  `text_edit()` / `text_box(h)` / `scrollable_page(h)` 等样式。
- 自绘面板：`View::self_drawing_panel(name, SelfDrawingPanelStyle, |panel| …)` 在每次 `build` 时按面板实际尺寸调用
  闭包，直接生成元素与局部命中区域；面板内部裁剪，适合日历、预览图这类自由绘制的控件。

容器与列表盒的细节见 [`container.md`](container.md)、[`list-box.md`](list-box.md)、
[`ui-layout.md`](ui-layout.md)；单选 / 复选 / 开关 / 滑轨 / 下拉按钮、下拉式列表、日期选择与
自绘面板见 [`view-controls.md`](view-controls.md)。

### 8.1 下拉选择（ComboBox）

`view::ComboBox` = `drop_down_button` + 一个辅助列表窗口（内置 `text_list`）：

- 状态：`items`、`selected`、`expanded`、已提交文字 `text`、过滤串，滚动句柄跨展开保留；
- 每帧先 `combo.sync(ctx)`，再把事件交给 `combo.handle(ctx, event)`：展开 / 收起、主窗口
  `Moved` / `Resized` 跟随、焦点 / 点回主窗口时收起、取回列表选择、应用尺寸变化；
- `combo.view(&mut view)` 画按钮（显示选中项 / 已提交文字 / 过滤串 / placeholder）；
- `combo.take_changed()` 返回一次新下标；`combo.take_text_changed()` 返回一次提交的新文字；
  `combo.close()` 收起列表（不改变选中项 / 已提交文字）；
- `set_enabled(false)` 变灰且**不产生命中区域**（不会派 `DropDownButtonChanged`）；
  `set_items` 在展开期间默认**锁住列表快照**（`lock_items = true`），外部改 `items` 不影响已打开的列表；
  `set_lock_items(false)` 时改 `items` 会立即刷新；
- `ComboBoxStyle.button.editable = true` 时按钮文字区是自绘编辑器（数字 / 普通文本都走
  `cloud-ui-text::Editor`）：输入内容作为过滤串传给 `text_list`，打字会展开列表；Enter / 点回主窗口 /
  失焦把输入提交为 `text`（能在选项里完全匹配则同时选中），Esc 取消本次输入；`text()` / `set_text()`
  读写已提交文字；
- 展开期间 `items` / 过滤串变化会按可见项数重算列表高度；主窗口 `Resized` 会重算列表宽度与位置；
- 列表窗口是 `Context::open_window` 的普通独立窗口，开 `no_activate`：展开时不抢焦点，
  输入框焦点留在主窗口；点行 / Esc / 点回主窗口 / 主窗口失去焦点都会收起；
- 焦点判定：主窗口收到 `Focused(false)` 时先看 `GetForegroundWindow()`；前台仍是主窗口或列表窗口
  就不收起，只有焦点真正离开这一组窗口才收起，避免 `no_activate` 辅助窗刚显示就被伪失焦关掉；
- 同一宿主有多个下拉式辅助窗口时，打开一个之前先调用另一个的 `close()`，避免两个顶层弹出窗
  互相抢焦点 / z-order；
- 列表窗口内容区左侧与按钮左侧对齐，宽度与按钮宽度一致；通常位于按钮正下方，间隔 **8 物理像素**；
  下方放不下时翻到按钮正上方，间隔同样 **8 物理像素**；位置按按钮屏幕矩形和辅助窗口自己的阴影留白计算；
- 鼠标在列表窗口内滚轮时，主窗口把滚轮转给列表（一格 3 行，`WindowId::scroll_by` 触发列表窗口自己的
  140 ms 平滑动画），不需要列表获得焦点。

### 8.2 日期选择（CalendarBox）

`view::CalendarBox` = `drop_down_button`（强制 `editable = false`）+ 一个辅助日历窗口：

- 状态：`selected` / `expanded` / `enabled` / `placeholder`；每帧 `calendar.sync()` +
  `calendar.handle(ctx, event)`，`take_changed() -> Option<CalendarDate>` 返回一次新日期；
  `close()` 收起日历；
- `calendar.view(&mut view)` 画按钮；未选中时显示 `placeholder`，选中后按 `CalendarStyle::date_format`
  显示（缺省 `YYYY-MM-DD`）；
- 新增 `month_mode`（月份模式）：`CalendarBox::month_mode()` / `set_month_mode()` 读写，缺省 `false`；
  展开时从主控件带入辅助窗口，窗口里的切换会写回主控件；
- 月份标题 `YYYY年MM月` 是命中区域：单击切换月份模式；
- `month_mode == false` 显示 7 列 × 6 行日期网格；`month_mode == true` 显示 3 列 × 4 行月份名称
  （一月…十二月），标题改为 `YYYY年`，当前月份用强调色块标出，单击月份切回日期模式并把当前月份改为该月；
- “今天”是只读属性，始终取系统当前日期（`CalendarDate::today()`），JSON 和外部 API 都不能指定；
- 滚轮在日历窗口上：日期模式向上切上一月、向下切下一月；月份模式向上切上一年、向下切下一年
  （事件 `delta` 的 `1.0` = 一格，累计处理高精度滚轮）；主窗口在指针位于日历窗口内时把滚轮转给日历；
- 鼠标移到 `<` / `>` 上时画一个与选中日期圆形同尺寸的 `surface_alt` 圆形高亮；`<` / `>` 的切换单位
  与滚轮一致（日期模式切月、月份模式切年）；
- 日历窗口是 `Context::open_window` 的普通独立窗口，开 `no_activate`：展开时不抢焦点；
  点空白处 / Esc / 点回主窗口 / 主窗口失去焦点都会收起；
- 焦点判定同 ComboBox：`Focused(false)` 时前台仍是主窗口或日历窗口就不收起；
  同一宿主同时有 ComboBox / CalendarBox 时，打开一个前先 `close()` 另一个；
- 位置：窗口内容区**右侧与按钮右侧对齐**，宽度取 `CalendarStyle::width()`（与当前 demo 的
  辅助窗口宽度一致，作为最小宽度）；通常位于按钮正下方，内容区顶部与按钮底部间隔 **8 物理像素**；
  下方放不下时翻到按钮正上方，内容区底部与按钮顶部间隔 **8 物理像素**；位置按按钮的屏幕矩形和
  辅助窗口实际 `GetWindowRect` 尺寸计算，阴影留白取辅助窗口自己的值；
- 窗口内容是一块 `View::self_drawing_panel` 自绘面板：月份标题、上一月 / 下一月、星期行与固定 6 行日期；
  当前选中的一天用强调色圆点，今天在日期外围画 2 物理像素的强调色圆环，悬停格子用 `surface_alt`；
- 不属于本月的相邻日期以弱化颜色显示，点它同样选中并收起；
- `CalendarStyle` 提供格子边长、内边距、标题 / 星期行高度、字号、每周第一天与星期标签；
  `week_start` 缺省周一，星期标签顺序固定为周一…周日；
- 禁用时按钮变灰且**不产生命中区域**；已展开的窗口收起。

### 8.3 界面文件（JSON）与 Rust 逻辑分离

界面可以写在 JSON 里，Rust 只保留状态与事件：`AppLayout::load` 读文件，`AppLayout::window()`
得到窗口选项，`Application::view` 每帧调 `AppLayout::build(&mut view, &theme, &data, maximized)`
展开页面树，再用 `View::build` 出图。文本里的 `{{path}}` 从每帧传入的 `serde_json::Value` 取值。

文件结构、支持的节点、数据绑定与错误处理见 [`app-layout.md`](app-layout.md)；
`crates/cloud-ui/examples/hello.json` + `hello.rs` 是最小示例。

## 9. 文本编辑

文本编辑全部自绘：`cloud-ui-text::Editor` 持有文本 / 光标 / 选区，`view::text_edit` 把文字、
选区、光标和背景画进 `Document`。

- `AppLayout` 的 JSON `text_edit` / `text_box` 与可编辑 `drop_down_button` / `combo_box`
  由布局统一管理焦点、键鼠与 IME；
- 不经过 `AppLayout` 的独立窗口用 [`TextEditField`] 管理一块输入（`update` 里 `handle`、
  每帧 `sync_ime`，再 `view`）；
- TSF 线程管理器与文本存储在 `text_tsf`，候选窗跟随自绘光标；数字模式关掉输入法上下文。

细节见 [`self-drawn-text-edit.md`](self-drawn-text-edit.md)。

## 10. 内置对话框

`MessageDialog` / `TextInputDialog` 是库内置的类：`new` 建实例、改属性、`show(self)` 同步阻塞。
宿主、模态、拖拽、文本输入与属性清单见 [`dialog.md`](dialog.md)。

## 11. 边界与未做

- 只做 Windows；没有 macOS / Linux 后端。
- 控件层尚未封装：通用 `SubpageContainer`、图片控件、列表虚拟化、滚动条拖动、按钮 hover / pressed 状态、
  焦点链。
- 普通窗口的完整语义尚未封装：应用菜单、拖拽缩放、Aero Snap。
- 窗口蒙版只支持纯色半透明；模糊 / 渐变不做。
- 文本编辑尚未接入 `View` 的显式焦点 API 与 `Tab` 焦点切换。
