# 自绘文本编辑框（self-drawn text edit）

状态：编辑核心、`TextLayout`、JSON `text_edit` / `text_box`、`TextInputDialog`、可编辑
`drop_down_button` / `combo_box` 的输入区，以及独立窗口用的 [`TextEditField`] 都已改为自绘；
支持点击 / 拖动定位光标、双击选词 / 三击全选、拖选越界自动滚动、撤销 / 重做、右键编辑菜单、
基础键盘编辑、剪贴板复制 / 剪切 / 粘贴、光标闪烁、placeholder / 密码 / 最大长度、
只读与 0–9 整数范围、连字 / 字形簇布局、Windows TSF 文本存储 / IMM32 组合串与候选窗跟随、
`LayoutEvent::TextChanged` / `TextFocusChanged` / `TextPreedit`。macOS / Linux 桥尚未接入。

windowless RichEdit 宿主（旧 `text_edit` 模块）已删除；UI 线程只保留 TSF 线程管理器
（`text_tsf::tsf`）与自绘文本存储（`text_tsf::text_store`）。

## 1. 目标

把 `text_edit` / `text_box` 从「windowless RichEdit + 宿主窗口」改成 Cloud UI 自绘，
为以后 macOS / Linux 等平台做准备：

- 文字、选区、光标、placeholder、IME preedit 全部画进窗口位图；
- 编辑状态归 `AppLayout`，输入法只负责 composition；
- 编辑核心不依赖窗口系统，可以纯 Rust 单测；
- 旧的 RichEdit 入口已全部迁完并删除。

## 2. 分层

```text
cloud-ui-text（新 crate，纯 Rust）
  Cursor / Affinity / Selection
  Editor：插入、删除、移动、选区、preedit、剪贴板文本
  Layout（后续）：换行、光标矩形、选区矩形、点击命中

cloud-ui
  AppLayout：TextEditState / TextBoxState、焦点、键盘路由
  View：背景、文字、选区、光标、preedit
  Document：ime_target（候选窗位置）

平台层（Windows / macOS / Linux）
  IME 开关、preedit / commit / cancel、候选窗定位、剪贴板
```

`cloud-ui-text` 不引用 `windows`、`cloud-ui` 或渲染器，方便跨平台复用和单测。

## 3. 编辑核心

`crates/cloud-ui-text/src/lib.rs`：

- `Cursor { caret, anchor, affinity }`：选区与光标；
- `Editor`：正文、光标、preedit、revision、numeric / password / max_length / read_only / integer_range；
- grapheme 级插入与删除，按词移动、双击取词；
- 撤销 / 重做：编辑前保存正文与光标快照；连续输入或连续删除合并成一步，
  光移动、点击、外部赋值会断开合并，外部 `set_text` 清空历史；
- `set_text` 处理外部 data 改动，保留并夹紧光标；
- `set_preedit` / `commit_preedit` / `cancel_preedit`；
- `display_text` 处理密码圆点；
- `revision` 给布局缓存用。

后续在同一 crate 增加 `layout` 模块：

- 输入：文本、preedit、宽度、字号 / 行高、是否换行、measure 回调；
- 输出：`lines`、`caret`、`selection` 矩形、点击坐标到 byte index；
- 单行水平滚动、多行垂直滚动；bidi 先留接口。

`crates/cloud-ui-text/src/layout.rs` 已实现：

- 单行 / 自动换行、显式 `\n`；
- 光标行与 x / y；
- 选区按行拆成矩形；
- `TextLayout::hit_test` 点击到光标；
- 密码模式按圆点位置计算；
- 单元测试用等宽假字体。

`View::self_drawn_text_edit` 输出背景、边框、选区、文字与光标；
`AppLayout` 把 JSON `text_edit` / `text_box` 与可编辑下拉按钮切到它：

- `LayoutState` 持有 `text_edits` 与 `focused_text`；
- `data` 文本变化时同步进 `Editor`，保留光标；
- 点击编辑框获得焦点，按点击位置放光标；拖动选择，双击选词；
- 发 `LayoutEvent::TextFocusChanged`；
- `AppEvent::Text` 与基础编辑键直接修改 `Editor`，发 `LayoutEvent::TextChanged`；
- Ctrl+C / X / V 走系统剪贴板；
- `text_box` 也用同一套自绘控件，按 `auto_wrap` 换行；
- 光标每 500ms 闪烁，窗口壳用低频计时器重绘；
- `AppEvent::ImePreedit` / `ImeCommit` / `ImeCancel` 已能驱动组合串、提交和取消；
- View 在光标处绘制组合串和下划线；
- Windows 主窗口同时接了两套输入法通道：
  - **IMM32**（旧式 IME）：`WM_IME_COMPOSITION` / `WM_IME_ENDCOMPOSITION` 读组合串，
    `ImmSetCompositionWindow` / `ImmSetCandidateWindow` 跟随候选窗；
  - **TSF**（微软拼音、云朵输入法等）：`text_tsf` 里的主窗口级 `ITextStoreACP`
    把自绘编辑框镜像成文本存储；`GetTextExt` 返回自绘光标的屏幕矩形，
    输入法的候选窗因此能贴在插入点下方。`ITfKeystrokeMgr` 吃掉的按键不再转成
    `AppEvent::Key`，紧接着的 `WM_CHAR` 也会屏蔽；
  - TSF 会话建成功时不再走主窗口的 IMM32 兼容层。

默认不开启，验证用：

```bash
cargo test -p cloud-ui --features self-drawn-text
cargo run --release -p activepanel --features self-drawn-text
```

## 4. 状态归属

`AppLayout` 新增：

```rust
struct LayoutState {
    text_edits: HashMap<String, TextEditState>,
    focused_text: Option<String>,
    // ...
}

struct TextEditState {
    editor: Editor,
    last_external: String,
    style: TextEditStyle,
}
```

数据绑定语义：

- data / JSON 里的 `text` 仍然可以控制显示值；
- 每帧比较 data 文本与 `last_external`：
  - 没变：保留光标、选区、滚动；
  - 变了：`editor.set_text`，光标夹紧，preedit 清空；
- 用户编辑后通知后端，下一帧 data 再传回。

## 5. 焦点与事件

- 点中编辑框：`focused_text = Some(name)`，同时置顶所在面板；
- 点空白：清除焦点；
- 鼠标三击全选，双击选词；双击后继续拖动按词扩展；拖选越出可见区时自动滚动；
- 右键编辑框：点在选区内保留选区，否则把光标挪到点击处，弹出「撤销 / 重做 /
  剪切 / 复制 / 粘贴 / 全选」菜单（Windows 原生弹出菜单，`crate::text_menu`）；
- `Tab` / `Shift+Tab` 按本帧编辑框的布局顺序循环切换焦点，并全选新焦点内容；
  多行 `text_box` 可用 `tab_key_function` 改为在插入点插入 `\t`（`insert`）或按段落缩进 / 取消缩进（`indent`），
  这两种模式下 Tab 不再切换焦点。

键盘路由：

- `Backspace` / `Delete`；`Ctrl+Backspace` / `Ctrl+Delete` 按词删除；
- 左右移动；`Ctrl+←/→` 按词移动；
- `↑/↓` 按视觉行移动并保留列位置，`PageUp/PageDown` 按可见高度翻页；
- `Home/End` 到当前视觉行首 / 行尾，`Ctrl+Home/End` 到全文首 / 尾；
- `Ctrl+A/C/X/V`，以及 `Ctrl+Insert` 复制、`Shift+Insert` 粘贴、`Shift+Delete` 剪切；
- `Ctrl+Z` 撤销，`Ctrl+Y` / `Ctrl+Shift+Z` 重做；
- `菜单键` / `Shift+F10` 在光标处打开编辑菜单；
- `Text` 插入字符；
- 单行 `Enter` 提交，多行插入换行；
- 编辑框消费后不再交给普通控件；
- `Esc` 等全局键仍由应用处理。

事件已迁到布局层，与 `ListSelected` 一致：

```rust
LayoutEvent::TextChanged { name, text }
LayoutEvent::TextFocusChanged { name, focused }
```

## 6. IME

`Document` 暴露：

```rust
pub struct ImeTarget {
    pub name: String,
    pub area: Rect,      // 光标矩形，窗口坐标
    pub multiline: bool,
}
```

窗口壳按 `Document.ime_target` 启用 / 关闭 IME，并设置候选窗位置。

平台桥：

```rust
trait ImeBridge {
    fn set_enabled(&mut self, enabled: bool);
    fn set_caret_area(&mut self, area: Option<Rect>);
    fn poll(&mut self) -> Vec<ImeEvent>;
    fn clipboard_get(&self) -> Option<String>;
    fn clipboard_set(&self, text: &str);
}
```

- Windows：主窗口级 TSF 文本存储（`text_tsf`），不再每个编辑框一个宿主窗口；
  `AppLayout` 每帧把焦点编辑框的文本 / 选区同步进线程镜像，输入法改写镜像后由
  `AppEvent::ImeStore` / `ImeSelection` 回写 `Editor`；
- macOS：`NSTextInputClient`；
- Linux：XIM / IBus；
- Android：`InputConnection`；
- iOS：透明 `UITextField` 只做 IME 桥，显示仍自绘。

### 6.1 自绘编辑框的 TSF 文本存储

`crates/cloud-ui/src/text_tsf/`：

- `mod.rs`：UI 线程内的镜像（焦点控件名、文本、选区，UTF-8 字节偏移）与事件队列；
- `text_store.rs`：`ITextStoreACP` 最小实现：
  - `GetTextExt` 直接返回 `apply_ime_caret` 写入的屏幕光标矩形；
  - `GetText` / `SetText` / `InsertTextAtSelection` / `GetSelection` / `SetSelection`
    读写镜像，偏移在 UTF-16 码元与 UTF-8 字节之间换算；
  - 格式化文本 / 嵌入对象 / 属性查询一律 `E_NOTIMPL`。

窗口层：

- 先看当前输入法，再选后端：
  - **微软拼音**：它的 TSF 组字在目前的 Windows 上不工作（微软自带的 UI-less 宿主也吃不到键），
    改走 **IMM32 兼容层**（`WM_IME_COMPOSITION`）；
  - 其他（云朵输入法等）：创建 `TsfContext`（复用 `text_tsf/tsf.rs` 的线程管理器）；
- 输入法切换用 `ITfActiveLanguageProfileNotifySink` 监听（IMM32 后端也监听），
  收到后立刻重选后端；`WM_INPUTLANGCHANGE` / 编辑框重新获得焦点也会复查一次；
- 有自绘编辑框焦点时 `SetFocus` 到该文档，失去焦点时收回；
- `WM_KEYDOWN` / `WM_KEYUP` 先给 `ITfKeystrokeMgr`，被吃掉就不派 `AppEvent::Key`，
  紧跟的 `WM_CHAR` 一并屏蔽；
- 文本存储改写后抛 `AppEvent::ImeStore` / `AppEvent::ImeSelection`，`AppLayout` 整段回写 `Editor`；
  事件里的偏移**已经是 UTF-8 字节**，不要再按 UTF-16 换算（否则中文会把光标推到末尾）；
- 输入法常在上一次按键返回后才异步改文本存储，所以**每帧**都收一次事件，
  并在 `SetText` 后主动 `InvalidateRect` 触发下一帧；
- `GetText` 要按 TSF 约定把 `acpend = -1` 当成「到文本末尾」，否则输入法读不到上下文；
- 光标矩形缓存必须用**屏幕坐标**，窗口移动后客户区位置不变也要重新上报。

IMM32 分支把组合串**当正文插进 `Editor`**（`ImePreedit` 时替换上一版组合串，
`ImeCommit` / `ImeCancel` 时替换 / 删除），组合串参与排版，后面的文字会后移，
不会和组合串叠在一起。

排查开关：设置 `CLOUDUI_IME_DEBUG=1` 后，定位 / 文本存储 / 后端选择会写到
`%TEMP%\cloudui-ime.<pid>.log`（每个进程一个文件，避免多实例混在一起）；
`CLOUDUI_NO_TSF=1` 可强制走 IMM32 做对照。

两条后端都把组合串当正文：TSF 由输入法直接改文本存储，IMM32 由 `AppLayout` 插入，
提交时输入法替换组合区间，不会出现「组合串和提交文本重叠」。

## 7. 渲染

整个编辑框（边框、背景、选区、文字、preedit、光标）都放进一个
`Element::SelfDrawingPanel { clip: true, opacity }`：

- 渲染器先画到一块**离屏画布**（双缓冲），再按 `opacity` 合成回窗口；
  编辑框每帧的重绘只在离屏层里发生，不会直接改窗口位图；
- 边框四边统一 `border_width`（左右不再额外多 2 点）；
- 文字 / 选区 / 光标的绘制区在边框内再留一个**圆角半径**的内边距，四边都不会贴住边框；
- 单行 `text_edit` 的总高度跟随所选字体：字体行高 + 上下各一份「边框宽度 + 圆角半径」；
  多行 `text_box` 仍用显式 `height` 作总高度；
- 选区背景用 `selection_background`，选区内的文字用独立的 `selection_color`，
  选区外的文字仍用 `text_color`；
- 多行编辑框的行间额外间距用 `line_spacing`（单位物理像素，缺省 6），
  渲染时按 `View` 的 DPI 换算成点；行步长 = 行高 + 间距，光标 / 选区高度仍是行高；
- `opacity` 对整个编辑框生效（`0.0` - `1.0`，JSON 属性名也�� `opacity`）。

- 多行 `text_box` 有竖向滚动条；关闭自动换行且内容超宽时还有底部横向滚动条。
  单行 `text_edit` 内容超宽时没有滚动条，但光标移动会自动横向滚动跟随。
  光标移动（键盘 / 输入 / IME / 点击）会把光标滚进可见区；用户手动滚轮或拖滑块后不再抢回，
  直到下一次输入。主窗口与对话框的多行输入都用滚轮竖向滚动，`Shift+滚轮` 横向滚动
  （没有横向可滚时退回竖向）。

鼠标指针进入编辑框时窗口壳切换成 I 型光标（`CursorKind::IBeam`），离开恢复。

焦点相关：`keep_selection_on_blur` 缺省 `false`，失去焦点（点到别处 / 窗口失活）时
取消选中、保留光标；设为 `true` 时保留选中文本。

单行编辑框用 `text_type`（`cloud_ui_text::TextType`）选择文本类型：

- `0` 纯文本（缺省）：接受任何文字，但拒绝 emoji；
- `1` 数值：只允许数字、最左侧负号与最多一个小数点，按「替换后的整段文本」校验
  （`.5`、`1.2.3`、字母都会被拒绝）；
- `2` 密码：只允许 ASCII 字母 / 数字 / 半角标点，中文、空格、全角标点、emoji 都会被拒绝；
  每个 grapheme 显示成半角 `*`，并禁止复制、剪切与粘贴到框里；
- `3` 富文本：纯文本再加上 emoji。

数值（以及 `integer_range`）不向窗口壳上报 IME 光标、忽略 `WM_IME_COMPOSITION`，不接输入法。
密码也关闭输入法，避免组合串把真实字符画出来。

`integer_range = Some((min, max))` 优先于 `text_type`：只允许 0-9，输入过程中限制上限 `max`，
外部赋值 / 提交时再检查 `min`；空串允许。整数范围同样关闭输入法。

`accessibility = read_only` 时仍可聚焦、选择、复制和移动光标，但插入、删除、剪切、粘贴、输入法提交
与撤销 / 重做都会被忽略；`accessibility = disabled` 时还会跳过焦点、鼠标命中和光标绘制，文字与
边框转灰；缺省 `full`。

`placeholder` 在正文和组合串都为空时画一段浅色提示；`max_length` 按 grapheme 截断输入与粘贴。
JSON `text_edit` 支持 `text_type`、`accessibility`、`integer_range`、`placeholder`、`max_length`；
`text_box` 支持 `accessibility`、`placeholder`、`max_length`，文本类型固定为富文本（接受 emoji）。

## 7.1 连字与字形簇

字体可以把相邻字符整形为一个字形簇（`fi`、`->`、`ffi` 等）。编辑框布局不再按
grapheme 累加宽度，而是使用渲染层返回的字形簇：

- `cloud_ui_text::ShapedGlyph { start, end, x, width }`：一个簇对应的原始字节范围与行内位置；
- `ShapedLine` / `ShapedText`：一行 / 一段文本的整形结果；
- `TextLayout` 的 `stops` 在簇内按 grapheme 均分，光标可以落在簇内部；`clusters`
  记录簇边界，选区绘制只在簇边界切分，避免把连字字形切成两半。

`TextEditStyle.family` 可以覆盖槽位字族；`TextEditStyle.ligature`（缺省 `false`）控制是否启用
`liga` / `clig` / `calt`。关闭时显式禁用这些 feature，退回逐 grapheme 整形。
JSON `text_edit` / `text_box` 对应 `font_family` 与 `ligature` 属性；多行始终按它生效，单行只对纯文本 / 富文本生效。

只有使用 `View::build_with_shaper`（或 `TextInputDialog` 的 `PainterShaper`）时才会走真实整形；
旧的 `View::build(measure)` 只有测量能力，仍按 grapheme 布局，并自动关闭连字渲染，
避免布局与绘制不一致。

RTL 行也走同一套字形簇：`ShapedGlyph` / `ShapedLine` 带 `rtl`，stop 按逻辑位置排列、
x 按视觉位置计算；左右方向键在 RTL 行上翻转。

编辑框每行输出一个 `Element::ShapedText`：渲染器重新整形整行，再按字节范围给每个字形
上色。这样连字、RTL、混合 bidi 都不会因为选区切分而破坏视觉顺序；选区背景按字形簇的
视觉位置合并成一段或多段矩形。

对话框里的多行输入可以拖动竖向 / 横向滚动条（滚轮仍可用），拖动后同样停止光标跟随。

`AppLayout` 每帧把编辑框画成 `Element` 列表，后续可加 `Element::InputText` 把一段编辑状态
交给渲染器，减少拼元素的成本。

光标闪烁由窗口壳定时器驱动，只在焦点编辑框上请求重绘。

## 8. 迁移阶段

- **阶段 0**：`cloud-ui-text` 编辑核心（已完成）；纯 Rust 测试。
- **阶段 1**：单行自绘 `text_edit`，先不接 IME；RichEdit 保留 fallback（已完成）。
- **阶段 2**：Windows TSF / IMM 接入，多行 `text_box`、剪贴板、拖选、双击选词（已完成；
  TSF 文本存储让候选窗跟随自绘光标，IMM32 保留给旧式输入法）。
- **阶段 2.5**：`TextInputDialog`、可编辑下拉按钮 / ComboBox、独立窗口 `TextEditField`
  全部迁完，删除 windowless RichEdit 宿主（已完成）。
- **阶段 3**：macOS / Linux / Android / iOS 平台桥；无障碍。

## 9. 风险

- IME / TSF 是最大工作量；候选窗与组合串需要自己维护；
- 文本布局要处理 CJK、bidi、emoji、组合字符和性能缓存；
- 自绘后 UIA / AccessKit 需要重新接；
- cpui 是 Apache-2.0，Cloud UI 是 MIT-0；借鉴分层可以，复制代码需保留 Apache 许可与 NOTICE。
