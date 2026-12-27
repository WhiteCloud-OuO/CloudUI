# 内置对话框（dialog）

## 0. 定位

`dialog` 是**辅助窗口模板的一种内置种类**（`AssetKind::Dialog`），正文布局由库内部代码生成，
用户不需要写 JSON，也不负责摆放标题栏 / 内容区 / 按钮组。

当前提供两种具体对话框：

- **消息对话框**（`MessageDialog`）：标题栏 + 图标 + 正文 + 1–4 个按钮，返回按钮下标；
- **文本输入对话框**（`TextInputDialog`）：标题栏 + 说明文字 + 单行 / 多行编辑框 + 确定 / 取消，返回字符串。

它们共用：

- `dialog::layout`：宽度、留白、正文折行、标题文字、按钮绘制；
- `dialog::DialogStyle`：字体、字号与颜色；
- `dialog::BlockingPanel`：同步模态宿主（禁用所有者、屏蔽编辑框、嵌套消息循环、恢复）；
- `AuxiliaryWindowTemplate::dialog`：owned window、置顶、自动模态、拖拽。

## 1. 类与属性

**所有对话框都是类**：先 `new` 建实例，再改属性，最后 `show(self)`。

```rust
let mut dialog = MessageDialog::new(title, text, icon, &["确定", "取消"]);
dialog.style.text_size = Some(15.0);
let index = dialog.show();           // u8：被点按钮下标 0..=3

let mut input = TextInputDialog::new(title, text, allow_multiline, default_text);
input.style.title_color = Some(color);
input.font_family = Some("Cascadia Code".to_owned());
input.ligature = true;
let text = input.show();             // String
```

- `show(self)` **吃掉实例**：Rust 借编译器保证 `show` 之后不能再改属性。
- 实例上的内容字段（`title` / `text` / `icon` / `buttons` / `allow_multiline` / `default_text` /
  `font_family` / `ligature`）和 `style` 都是公开的，`show` 之前随便改。

### 1.1 `DialogStyle`

| 属性 | 缺省 | 意思 |
|---|---|---|
| `font` | 渲染器缺省槽 | 正文 / 标题 / 按钮用的字体槽 |
| `text_size` | 14 | 正文与按钮字号（点） |
| `title_size` | 标题栏缺省（13） | 标题字号（点） |
| `background` | 主题背景色 | 面板底色 |
| `title_color` | 主题次要文字色 | 标题颜色 |
| `text_color` | 主题正文色 | 正文 / 编辑框文字颜色 |
| `button_background` | 主题按钮填充色 | 按钮底色 |
| `button_text_color` | 主题按钮文字色 | 按钮文字颜色 |
| `button_border` | 主题按钮边框色（默认透明） | 按钮边框颜色，`a == 0` 时不画 |
| `button_background_hovered` | 主题按钮悬停填充色 | 悬停时按钮底色 |
| `button_text_color_hovered` | 主题按钮悬停文字色 | 悬停时按钮文字颜色 |
| `button_border_hovered` | 主题按钮悬停边框色 | 悬停时按钮边框颜色 |
| `button_height` | 主题按钮高度 | 对话框按钮高度（点） |
| `input_height` | 主题单行编辑框高度 | 对话框里单行编辑框的固定高度（点）；`None` 按字体行高 |
| `use_window_animation` | `false` | 是否启用对话框高度动画：出现 1 → 目标高度，关闭前缩回 1 再销毁 |
| `window_animation_time` | `220` | 高度动画时长（毫秒），出现与收起共用 |

消息 / 文本输入 / 文本列表三种对话框的按钮都支持常态与悬停两套颜色，指针移入移出按 120ms 过渡。

`use_window_animation = true` 时对话框由宿主（`BlockingPanel`）播放高度动画：
打开前先把整帧渲染一次，窗口按 1 点高度显示后展开到目标高度（动画期间贴的还是那张整帧，按窗口裁剪，
不逐帧重排）；关闭（按钮 / 取消）先缩回 1 点再销毁。动画期间鼠标、键盘、IME 全部屏蔽，结束后才接受输入。
动画期间**不画阴影**（`AuxiliaryWindowTemplate::set_shadow_hidden`，留白照旧），展开结束后恢复阴影并重画这一帧；
收起动画同样先去掉阴影。

颜色覆盖写进主题副本；字号 / 字体槽作为参数传给标题、正文、按钮与编辑框的排版。
未设置的项跟随浅色主题。

### 1.2 共用尺寸

- 宽度固定 380 点；内容区左右与底部留白 20 点；
- 标题栏与主窗口一致：高 36 点、左留白 16 点、13 点字号、次要文字色；
  **没有关闭按钮，标题栏下不画分隔线**；
- 正文行距 4 点；按钮高 32 点、间距 8 点、最小宽 72 点；
- 从窗口边缘越出去的内容不显示（整块绘制按文档尺寸裁剪）。

## 2. 同步模态宿主

`show` 是**同步阻塞**的：

1. 取线程本地「当前窗口」（`crate::current`）作为所有者、渲染器与主题来源；没有当前窗口时异常终止；
2. 生成 `Document`，用 `AuxiliaryWindowTemplate::dialog` 建 owned window；
3. 禁用所有者窗口（`EnableWindow(FALSE)`）；
4. 记录当前焦点，居中显示对话框；
5. 跑嵌套 `GetMessageW` 循环，直到按钮回调（或编辑框里的回车 / `Esc`）设置结果并 post 唤醒消息，或窗口被销毁；
6. 恢复：重新启用所有者、把焦点还给打开前的窗口。

`buttons` 为空或超过 4 个、没有当前窗口、渲染器未就绪等非法状态一律
`std::process::abort()`，不使用 panic。

> 所有者窗口在 `Application::update` 里打开对话框时，正处在自己的绘制 / 更新借用中；
> 因此宿主列表必须由窗口在进入 UI 上下文时携带，不能在对话框里回查窗口对象。

## 3. 消息对话框

```rust
MessageDialog::new(title, text, icon, buttons: &[&str]) -> MessageDialog
```

- **布局**：标题栏 / 内容区（左 SVG + 右 `TextBlock`）/ 按钮组；
- **文本**：`\n` 硬换行，按内容区宽度自动折行；`\\` 表示反斜杠；
- **图标**：`""`（不画图）/ `failure` / `success` / `query` / `warning`；
  四张 SVG 直接作为字符串常量内嵌，保留源色，不跟随主题染色；
- **按钮**：1–4 个文字按钮，右对齐；返回被点按钮下标 `0..=3`；
- **没有关闭按钮**，必须点一个按钮；窗口被外部销毁时按 0 处理。

## 4. 文本输入对话框

```rust
TextInputDialog::new(title, text, allow_multiline, default_text) -> TextInputDialog
```

- **布局**：标题栏 / 说明文字 + 编辑框 / 确定 + 取消；
- `allow_multiline = true` 用多行 `text_box`（高 110 点），否则用单行 `text_edit`（高 34 点）；
- 编辑框是**自绘控件**（和 JSON 的 `text_edit` / `text_box` 同一套 `cloud-ui-text::Editor` 与排版），
  背景、边框、光标、选区、组合串都由 `dialog::text_editor::TextEditor` 画进对话框文档；
- 对话框的嵌套消息循环在 `DispatchMessageW` 之前把键鼠 / IME / `WM_TIMER` 先交给编辑器，
  编辑框消费的消息不再派发；鼠标在编辑框内是 I 型光标；
- 打开即把焦点交给编辑框并**全选缺省文本**，直接输入就是替换；
- 键盘：单行 `Enter`、多行 `Ctrl+Enter` 确定；`Esc` 取消（输入法组合中先取消组合，再按一次才关对话框）；
- **确定** → 编辑框当前内容；
- **取消** → `default_text`；`default_text` 为空时返回空串；
- 单行模式下，`default_text` 里的真实换行显示为字面量 `\n`，确定后原样返回。

## 5. 拖拽

内置对话框模板的 `allow_mouse_drag` **始终为 `true`**：在非按钮 / 非区域处按下左键，超过 4 像素后
开始拖拽；`SetCapture` 保证拖出窗口仍连续。普通辅助窗口默认 `allow_mouse_drag = false`，需要显式
打开才能拖拽（见 [`windows.md`](windows.md) §4.1）。

- 对话框是模态辅助窗口，拖拽时自身和**所有者**按相同位移一起移动；
- 模态拖拽期间所有者仍是模态状态：`EnableWindow` 保持禁用，拖拽只改窗口位置，不恢复鼠标 / 键盘输入；
- 拖拽后的左键抬起**不再派发点击**，避免从空白处拖到按钮上误触；
- `WM_CAPTURECHANGED` 清掉旧起点。

### 5.1 跟着一起移动的窗口

窗口蒙版（以及其它独立顶层窗口）不会跟着父窗口或所有者移动。对话框拖拽时按相同位移搬运：所有者当前的窗口蒙版以及 `CurrentWindow.followers` 里登记的其它顶层窗口。

## 6. 光标

- 辅助窗口类注册箭头光标，窗口过程在 `WM_SETCURSOR` / `HTCLIENT` 时显式恢复箭头；
- 文本输入对话框的自绘编辑框在鼠标位于输入区时自己设置 I 型光标；
- 鼠标从编辑框移回对话框面板时，光标恢复箭头，不会停在 I 型。

## 7. 生命周期与模态栈

- 创建即模态：`Assets::add` 看到 `AssetKind::Dialog` 就压到模态栈顶，调用方不需要、也不允许再
  `set_modal(true)`；
- 栈顶原来有普通模态（或外层 dialog）时先临时挂起，dialog 销毁后恢复下一个；嵌套 dialog 同理；
- dialog 位于最顶层，并且是所有者的 owned window；无论所有者是否置顶都置顶；若所有者原本置顶，
  显示期间暂时取消所有者置顶、销毁后恢复（见 [`windows.md`](windows.md) §4.1）；每次显示 / 开蒙版后再提到最前；
- 创建时如果焦点在别的资产上，先经桥接交还所有者，再由所有者指定给 dialog；
- 生命周期内 `set_modal(false)` 与 `hide` 都不允许；非法调用直接异常终止；
- 可选蒙版：`DialogOptions::mask = true` 时 dialog 记录所有者原来的蒙版并切到半透明遮罩，
  销毁前恢复原蒙版。
