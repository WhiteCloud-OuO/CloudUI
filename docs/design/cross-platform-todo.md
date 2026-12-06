# 自绘编辑框跨平台改造 TODO

状态：待实施。当前仓库只在 Windows 上编译 / 运行；`cloud-ui-text` 的编辑核心已经与平台无关。
本文只列改造内容与步骤，不包含具体平台实现代码。

## 1. 目标

让 `text_edit` / `text_box`（以及它们依赖的 `TextEditField`、`TextInputDialog`）
可以在 Windows / macOS / Linux 上使用同一套 JSON、同一套编辑行为：

- 同一份 `TextEditStyle`、`TextType`、`TextLayout`、撤销 / 重做、密码 / 数值 / 富文本规则；
- 同样的键鼠 / 剪贴板 / 右键菜单 / 滚动行为；
- 平台差异只留在窗口壳、IME、字体、剪贴板和呈现层。

非目标：

- 不在本轮实现 macOS / Linux 壳；
- 不重写 `cloud-ui-text` 的编辑核心；
- 不新增富文本 run / 图片 / 超链接；
- 不处理无障碍（UIA / AccessKit / AT-SPI），另立任务。

## 2. 当前阻塞点

| 位置 | 现状 | 影响 |
|---|---|---|
| `crates/cloud-ui-text/` | 纯 Rust，只有 `unicode-segmentation`，无 `windows::` / `target_os` | ✅ 可直接复用 |
| `crates/cloud-ui-core/` | 纯 Rust 布局核心，无平台引用 | ✅ 可直接复用 |
| `crates/cloud-ui-render/src/fonts/mod.rs` | `platform` 只有 Windows 实现（`fonts/windows.rs`、`fonts/directwrite.rs`） | ❌ 非 Windows 无法编译字体库 |
| `crates/cloud-ui-render/src/lib.rs` | `Color` 的导出带 `#[cfg(target_os = "windows")]` | ⚠️ 非 Windows 的公开 API 不完整 |
| `crates/cloud-ui/src/lib.rs` | `app` / `app_layout` / `view` / `dialog` / `text_field` / `mask` / `painter` / `monitor` / `layered` / `window*` 等全部 `#[cfg(windows)]` | ❌ 没有非 Windows 壳 |
| `crates/cloud-ui/src/clipboard.rs` | 未加条件，直接 `use windows::...` | ❌ 非 Windows 编译失败 |
| `crates/cloud-ui/src/text_tsf/` | 未加条件，直接 `use windows::...` | ❌ 非 Windows 编译失败 |
| `crates/cloud-ui/src/text_menu.rs` | Windows 原生 `TrackPopupMenuEx` | ⚠️ 每个平台都要一套菜单 |
| `crates/cloud-ui/src/view/text_edit.rs` | 无 `windows::`，只依赖 core / render / text | ✅ 逻辑可移植 |
| `crates/cloud-ui/src/app_layout.rs` | 文本逻辑只在鼠标捕获、剪贴板、右键菜单处用 Win32 | ✅ 可拆出控制器 |
| `crates/cloud-ui/src/text_field.rs` | 只有 `SetCapture` / `ReleaseCapture` 两处 Win32 | ✅ 可拆出捕获接口 |
| `crates/cloud-ui/src/dialog/text_editor.rs` | TSF / IMM32 / 分层对话框 / 消息过滤 | ❌ 需要平台桥 |

## 3. 目标分层

```text
cloud-ui-text                 纯 Rust：Editor / TextType / TextLayout / 撤销 / 剪贴板语义
cloud-ui-core                 纯 Rust：布局 / 尺寸 / Node
cloud-ui-widgets（新增）      纯 Rust：TextEditStyle / TextGeometry / 绘制元素 / 滚动目标
cloud-ui-platform（新增）     平台服务 trait：窗口、IME、剪贴板、菜单、光标、字体测量
cloud-ui-render               跨平台软件渲染 + 各平台字体 / 位图呈现
cloud-ui                     应用层：AppLayout / View / Dialog，只通过 platform trait 访问系统
```

原则：

- `cloud-ui-text` 和 `cloud-ui-widgets` 中禁止出现 `windows::`、`cocoa`、`gtk`、`x11` 等平台符号；
- 平台能力通过 trait 注入，不在业务代码里 `cfg` 分支；
- JSON、`TextEditStyle`、`TextType`、事件名跨平台保持一致。

## 4. 改造步骤

### 阶段 0：基线与 CI

- [ ] 记录当前 Windows 行为基线：`cargo test --workspace`、`cargo clippy --workspace --all-targets -- -D warnings`；
- [ ] 为 `cloud-ui-text` 增加 Linux / macOS CI job（至少 `cargo test -p cloud-ui-text`）；
- [ ] 为 `cloud-ui-core` 增加同样的跨平台 CI；
- [ ] 在文档中标注 Windows 之外的 target 目前仍会失败，避免误判。

### 阶段 1：抽出平台无关的文本控件层

- [ ] 新建 `crates/cloud-ui-widgets`（或等价 crate），依赖 `cloud-ui-core`、`cloud-ui-render`、`cloud-ui-text`；
- [ ] 迁移 `crates/cloud-ui/src/view/text_edit.rs` 中的：
  - [ ] `TextEditStyle`
  - [ ] `TextGeometry`
  - [ ] `single_line_height` / `control_gap`
  - [ ] `measure`
  - [ ] `add_self_drawn` / `add_self_drawn_content` / `add_self_drawn_impl`
  - [ ] `push_scroll_target`
- [ ] `cloud-ui` 只做 `pub use` 兼容导出，避免破坏现有 JSON / 应用代码；
- [ ] 迁移后运行 Windows 全量测试，确认零行为变化。

### 阶段 2：抽出文本编辑控制器

把 `crates/cloud-ui/src/app_layout.rs` 里与平台无关的部分收进 `TextEditController`：

- [ ] 状态：`Editor`、`TextGeometry`、`TextEditStyle`、`multiline`、`focused`、`text_drag`、`vertical_goal`、`preedit`、鼠标捕获状态；
- [ ] 输入事件（平台中立）：
  - [ ] `PointerDown` / `PointerUp` / `PointerMove`
  - [ ] `Wheel { delta, shift }`
  - [ ] `Key { code, ctrl, shift }`
  - [ ] `Text`
  - [ ] `ImePreedit` / `ImeCommit` / `ImeCancel` / `ImeStore` / `ImeSelection`
  - [ ] `Focus` / `Blur`
- [ ] 输出：
  - [ ] `Changed` / `FocusChanged` / `Preedit`
  - [ ] `RequestRedraw`
  - [ ] `Capture(bool)`（鼠标捕获）
  - [ ] `OpenMenu { can_cut, can_paste, ... }`
  - [ ] `SetCursor(IBeam / Default)`
- [ ] 保持现有行为：
  - [ ] 双击选词、三击全选、拖选越界滚动
  - [ ] 上下 / PageUp / PageDown / 视觉行 Home-End
  - [ ] 按词删除、撤销 / 重做
  - [ ] `TextType` 校验、密码禁止复制剪切粘贴
  - [ ] IME 组合串参与排版
- [ ] 用控制器测试替换 `AppLayout` 里可搬运的文本测试，确保 Windows 之外也能跑。

### 阶段 3：定义平台服务 trait

在 `cloud-ui-platform`（或 `cloud-ui` 的 `platform` 模块）定义：

- [ ] `Clipboard { get_text, set_text }`
- [ ] `ImeBridge { set_enabled, set_caret_rect, poll, commit, cancel }`
- [ ] `TextMenu { show(state) -> Option<MenuAction> }`
- [ ] `MouseCapture { set, release }`
- [ ] `TextMeasure { measure(text, font, size) -> (width, height) }`
- [ ] `CursorController { set(IBeam / Default) }`
- [ ] `RedrawScheduler { request, request_after }`
- [ ] `WindowHost`（窗口、DPI、位图呈现、输入事件）

Windows 现有实现包一层 trait；macOS / Linux 各写新实现。

### 阶段 4：渲染层跨平台

- [ ] 去掉 `crates/cloud-ui-render/src/lib.rs` 中 `Color` 的 `#[cfg(target_os = "windows")]`；
- [ ] 把 `fonts::platform` 改成按 `#[cfg(target_os)]` 选择：
  - [ ] `fonts/windows.rs`（现有 DirectWrite）
  - [ ] `fonts/macos.rs`（CoreText）
  - [ ] `fonts/linux.rs`（fontconfig / cosmic-text）
- [ ] 保留 `cosmic-text` 作为排版核心，平台层只负责找字体文件与界面字体清单；
- [ ] 位图呈现：
  - [ ] Windows：现有分层窗口 / `UpdateLayeredWindow`；
  - [ ] macOS：`NSView` / `CALayer` / `CGImage`；
  - [ ] Linux：X11 / Wayland `wl_shm`（或先用 winit 软呈现）。

### 阶段 5：macOS 壳

- [ ] 窗口 / 事件：`NSApplication`、`NSWindow`、`NSView`、鼠标 / 键盘事件；
- [ ] IME：`NSTextInputClient`（组合串、选区、候选窗、光标矩形）；
- [ ] 剪贴板：`NSPasteboard`；
- [ ] 光标：`NSCursor.iBeam`；
- [ ] 右键菜单：自绘菜单（建议）或 `NSMenu`；
- [ ] DPI：`backingScaleFactor`；
- [ ] 对话框 / 辅助窗口 / 蒙版：按 Windows 的语义重写；
- [ ] 托盘：`NSStatusItem`（若产品需要）。

### 阶段 6：Linux 壳

- [ ] 窗口 / 事件：winit / GTK / Smithay 任选，先保证 X11 可用；
- [ ] IME：IBus / XIM（优先 IBus），Wayland 下用 `text-input` 协议；
- [ ] 剪贴板：X11 selection / Wayland data device；
- [ ] 光标：`XCURSOR` / `wl_cursor`；
- [ ] 右键菜单：自绘菜单；
- [ ] DPI：Xft.dpi / Wayland scale；
- [ ] 字体：fontconfig + 中文字体清单；
- [ ] 托盘：StatusNotifierItem / AppIndicator（若产品需要）。

### 阶段 7：测试与验收

- [ ] `cloud-ui-text` 在 Windows / macOS / Linux 都能跑单元测试；
- [ ] 控制器在三个平台跑同一组事件序列测试；
- [ ] 三个平台跑同一个 demo JSON，检查：
  - [ ] 输入中文（IME）
  - [ ] 输入 emoji（RichText）
  - [ ] 密码文本显示 `*`，禁止复制 / 剪切 / 粘贴
  - [ ] 数值 / `integer_range` 拒绝非法输入
  - [ ] 撤销 / 重做、右键菜单
  - [ ] 多行滚动、`Shift+滚轮`、拖滚动条
  - [ ] 拖选越界自动滚动
  - [ ] 光标闪烁、I 型指针
- [ ] `cargo clippy --workspace --all-targets -- -D warnings` 在三平台通过；
- [ ] 文档更新：`docs/design/self-drawn-text-edit.md`、`app-layout.md`、本文件。

## 5. 平台能力对照

| 能力 | Windows | macOS | Linux |
|---|---|---|---|
| 窗口 / 事件 | 现有 `app` | 待实现 | 待实现 |
| IME | TSF + IMM32（现有） | `NSTextInputClient` | IBus / XIM / Wayland |
| 剪贴板 | `clipboard.rs`（现有） | `NSPasteboard` | X11 / Wayland |
| 字体 | DirectWrite（现有） | CoreText | fontconfig |
| 光标 | `SetCursor`（现有） | `NSCursor` | XCursor / wl_cursor |
| 右键菜单 | `text_menu.rs`（现有） | 自绘或 `NSMenu` | 自绘 |
| 分层 / 蒙版窗口 | 现有 | 待实现 | 待实现 |
| 辅助窗口 / 对话框 | 现有 | 待实现 | 待实现 |
| 托盘 | 现有 | `NSStatusItem` | StatusNotifierItem |

## 6. 风险

- **IME 最大**：Windows TSF 的文本存储语义不能直接复用到 macOS / Linux；组合串、候选窗、光标矩形要逐平台验证；
- **原生菜单**：三平台 API 差异大，建议统一改成自绘菜单，减少分支；
- **字体与 emoji**：RichText 允许 emoji，但彩色字形、字体回退、不同平台字体清单差异较大；
- **bidi**：`Cursor::Affinity` 只是接口，当前没有 bidi 算法；
- **DPI / 缩放**：各平台缩放策略不同，需要统一到点坐标；
- **无障碍**：UIA / AccessKit / AT-SPI 需要单独设计；
- **测试环境**：Linux / macOS CI 需要窗口环境或离屏渲染，不能只跑纯逻辑测试。

## 7. 完成标准

- 非 Windows 平台可以编译 `cloud-ui`（至少一个 Linux target、一个 macOS target）；
- `text_edit` / `text_box` 在三个平台行为一致，JSON 无需按平台分支；
- 平台差异全部收敛在 `platform` 层与 `cloud-ui-render` 的字体 / 呈现层；
- `cloud-ui-text` 与 `cloud-ui-widgets` 保持零平台依赖。
