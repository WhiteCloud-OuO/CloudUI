# 应用布局文件（JSON）

## 0. 基本规则：前后端分离

**应用界面设计尽可能写在 JSON 文件里，Rust 只保留状态、事件与交互逻辑。**

| 层 | 文件 | 负责 |
|---|---|---|
| 前端 | `*.json` | 窗口标题 / 尺寸、页面树、控件、静态文字与 `{{...}}` 占位 |
| 后端 | `*.rs` | `Application` 状态、事件处理、主题切换、弹对话框、数据来源 |

能写成 JSON 的应用页面不要退回 Rust 手搭 `View`；JSON 加载器缺的节点类型应扩展
[`AppLayout`](../../crates/cloud-ui/src/app_layout.rs)，而不是在 Rust 里长期复制一份界面。
例外只限库内部控件测试、渲染 / 画布级原型、动态内容暂无法用 JSON 表达的部分，
且应尽量局限在测试或临时原型里。

`Application::view` 不再手写控件树，只准备这一帧的数据并调用
[`AppLayout::build`](../../crates/cloud-ui/src/app_layout.rs)：

```rust
let data = json!({ "user": self.user, "theme_label": ... });
self.layout.build(&mut view, &theme, &data, ctx.is_maximized());
view.build(|text, slot, size| ctx.measure_text(text, slot, size))
```

示例见 `crates/cloud-ui/examples/hello.json` 与 `hello.rs`；完整示例程序
`apps/cloud-ui-demo` 也按 `demo.json` ↔ `demo.rs`、`p0.json` ↔ `p0.rs`、`child.json` ↔ `child.rs`
拆分，`main.rs` 只留入口。

## 1. 加载

```rust
let layout = AppLayout::load("ui/hello.json")?;   // 或 AppLayout::parse(text)
let options = layout.window();                    // WindowOptions
run_native(options, App { layout, ... })?;
```

- 文件上限 4 MB；UTF-8（允许 BOM）；
- 根必须是对象；`page` 必需；可选的 `version` 只接受 `2`；
- 读到不支持的节点类型 / 字段值会返回 `LayoutError`，不会静默丢掉界面；
- 含 `active_panel` 的布局必须用 `AppLayout::load`（子页面 `src` 相对布局文件）或
  `AppLayout::parse_with_sources(text, &[(src, text)])`（`include_str!` 内嵌 demo / 测试）；
  普通 `parse` 遇到 `active_panel` 会明确报错。

## 2. 文件结构

```json
{
  "version": 2,
  "window": {
    "title": "CloudUI Hello",
    "size": [520, 260],
    "minimum_width": 420,
    "minimum_height": 220,
    "title_bar": true,
    "caption_height": 36,
    "corner_radius": 12,
    "show_close": true,
    "show_maximize": true,
    "show_minimize": true,
    "allow_resize": true
  },
  "page": {
    "layout": { "direction": "column", "gap": 12, "padding": 16 },
    "children": []
  }
}
```

### 2.1 `window`

所有窗口都是无边框分层窗口，标题栏、圆角和阴影由自绘内容负责，不再使用系统标题栏和边框。

| 字段 | 缺省 | 意思 |
|---|---|---|
| `title` | `"CloudUI"` | 窗口标题；也是自绘标题栏文字 |
| `size` | `[800, 600]` | 初始客户区尺寸（点） |
| `minimum_width` | 创建时的 `size[0]` | 最小客户区宽（点）；`null` 或缺省 = 用创建宽度 |
| `minimum_height` | 创建时的 `size[1]` | 最小客户区高（点）；`null` 或缺省 = 用创建高度 |
| `title_bar` | `true` | 是否画自绘标题栏 |
| `caption_height` | 标题栏开启时 36 | 标题栏拖动区高度（点） |
| `corner_radius` | 12 | 窗口圆角（点） |
| `show_close` | **必填** | 是否显示关闭按钮 |
| `show_maximize` | **必填** | 是否显示最大化 / 还原按钮 |
| `show_minimize` | **必填** | 是否显示最小化按钮 |
| `allow_resize` | **必填** | 是否允许鼠标拖拽窗口边缘改变尺寸 |
| `close_hover_back_color` | 主题（红） | 关闭按钮悬停背景色 |
| `close_hover_fore_color` | 主题（白） | 关闭按钮悬停时 `╳` 图标颜色 |
| `minimize_hover_back_color` | 主题（淡灰） | 最小化按钮悬停背景色 |
| `minimize_hover_fore_color` | 主题（黑） | 最小化按钮悬停时 `—` 图标颜色 |
| `maximize_hover_back_color` | 主题（淡灰） | 最大化 / 还原按钮悬停背景色 |
| `maximize_hover_fore_color` | 主题（黑） | 最大化 / 还原按钮悬停时 `□` 图标颜色 |

四个 `show_*` / `allow_resize` 字段缺失或不是布尔值会直接报 `LayoutError`，不会静默兜底。

六个 `*_hover_*_color` 都是可选颜色，值支持 `#RRGGBB` / `#AARRGGBB`；缺省用当前主题
（`Theme::title_bar()`）。QuickColorBox 示例用的是浅色主题，缺省效果即关闭按钮红底白字、
最小化 / 最大化按钮淡灰底黑字。`*_fore_color` 用于绘制内置字形或 SVG 里的 `╳` / `—` / `□`。

`window()` 会把它们转成 `WindowOptions`；其余窗口选项（托盘、蒙版、渲染设置）仍由 Rust 侧设置。

`minimum_width` / `minimum_height` 各自独立：哪一维省略或写 `null`，就用窗口创建时的对应
`size` 维度作为最小值；两维都省略时窗口**创建出来就是最小尺寸状态**，只能放大、不能缩小。
写了比初始尺寸更大的最小值时，创建尺寸会先抬到最小值再建窗口。

## 3. 节点

### 3.1 容器

```json
{
  "type": "stem",
  "layout": {
    "type": "flex",
    "direction": "row",
    "wrap": true,
    "justify": "space-between",
    "align": "stretch",
    "gap": 12,
    "padding": 12
  },
  "children": []
}
{ "type": "panel", "padding": 16, "children": [] }
```

| 类型 | 说明 |
|---|---|
| `page` / `stem` | 无外观的布局分组；`layout.type` 为 `flex` / `responsive` / `grid` |
| `panel` | 有主题底色 / 圆角的面板；`padding` 可覆盖主题缺省，子节点按纵向排列（间距 8） |

`page` 本身就是根 `stem`，必须有 `children`。`panel` 本身固定纵向布局；需要自定义方向 / 网格时在 `panel` 里放一个 `stem`。

`page.scroll` 可选，缺省 `true`：页面内容超出窗口时自动放进标题栏下方的纵向滚动视口；`false` 时保持旧的裁切行为。

#### 3.1.1 尺寸与响应式

所有流式节点（容器和控件）都支持通用尺寸 / flex 属性：

```json
{
  "type": "panel",
  "width": "50%",
  "height": "auto",
  "min_width": 240,
  "max_width": 960,
  "min_height": 80,
  "max_height": 400,
  "grow": 1,
  "shrink": 1,
  "align_self": "stretch",
  "children": []
}
```

| 字段 | 说明 |
|---|---|
| `width` / `height` | 数字（点）、`"50%"`（相对父节点 content box）、`"auto"`、`{{path}}` 数字绑定 |
| `min_width` / `max_width` / `min_height` / `max_height` | 数字（点），不能为负数；min 不能大于 max |
| `grow` / `shrink` | 非负数，参与父 flex 的主轴空间分配 |
| `align_self` | `start` / `center` / `end` / `stretch`，覆盖父容器的 `align` |
| `column` / `row` | grid 单元格位置，0 起 |
| `column_span` / `row_span` | grid 跨列 / 跨行，缺省 1 |

`text_box` / `scrollable_page` 的 `height` 也按同一规则解析，旧数字写法保持不变，另支持百分比、`"auto"` 和 `{{path}}`。

**flex 布局**：

| 字段 | 缺省 | 说明 |
|---|---|---|
| `direction` | `column` | `row` / `column` |
| `wrap` | `false` | 空间不足时是否换行 |
| `justify` | `start` | `start` / `center` / `end` / `space-between` / `space-around` / `space-evenly` |
| `align` | row→`center`，column→`start` | `start` / `center` / `end` / `stretch` |
| `gap` / `padding` | 0 | 点 |

**responsive 布局**：等价于横向 flex + 自动换行；`min_item_width` 给没有单独写 `min_width` 的直接子节点一个最小宽度，卡片会随窗口宽度自动换行：

```json
{
  "type": "stem",
  "layout": { "type": "responsive", "min_item_width": 220, "gap": 12 },
  "children": [
    { "type": "panel", "children": [{ "type": "label", "text": "卡片 A" }] },
    { "type": "panel", "children": [{ "type": "label", "text": "卡片 B" }] }
  ]
}
```

**grid 布局**：`columns` / `rows` 使用轨道数组，规则与 `table.columns` 相同：

```json
{
  "type": "stem",
  "layout": {
    "type": "grid",
    "columns": [220, "1fr", "30%"],
    "rows": ["auto"],
    "gap": 12
  },
  "children": []
}
```

`columns` 也可以直接写正整数 `N`，表示 `N` 个 `1fr` 列。

**断点**：每个 `layout` 可带 `breakpoints` 数组，按当前布局的可用内容宽度选择并覆盖布局参数（根页面即窗口内容宽度，子页面为面板内容宽度）：

```json
"breakpoints": [
  { "max_width": 720, "direction": "column", "gap": 8 },
  { "max_width": 480, "gap": 6 }
]
```

- `max_width` 必填且为正数；
- 从大到小应用所有满足 `窗口宽度 <= max_width` 的断点，窄断点覆盖宽断点；
- 只改布局参数（方向、换行、对齐、间距、grid 轨道、`min_item_width`），不改页面树、不改字号；
- flex 断点不能覆盖 `columns` / `rows` / `min_item_width`；grid 断点不能覆盖 `direction` / `wrap` / `justify` / `align`；responsive 断点不能覆盖 `direction` / `wrap` / `columns` / `rows`。

### 3.2 基础控件

```json
{ "type": "label", "text": "你好，{{user.name}}" , "style": "muted" }
{ "type": "text_block", "text": "一段会自动换行的说明", "max_lines": 3 }
{ "type": "text_button", "name": "ok", "text": "确定" }
{ "type": "text_edit", "name": "input", "text": "{{user.name}}" }
{ "type": "text_edit", "name": "count", "text": "42", "text_type": 1 }
{ "type": "text_box", "name": "notes", "text": "第一行\n第二行", "height": 80 }
{ "type": "radio_button", "name": "mode-a", "group": "mode", "index": 0, "value": "{{mode_a}}" }
{ "type": "check_box", "name": "remember", "value": "{{remember}}" }
{ "type": "switch", "name": "enabled", "value": "{{enabled}}" }
{ "type": "numeric_slide_rail", "name": "volume", "width": 160, "minimum": 0, "maximum": 100, "value": "{{volume}}" }
{ "type": "button_slide_rail", "name": "nav", "list": ["输入", "候选", "词库"], "selected": 0, "width": "100%", "height": 44 }
{ "type": "hint_box", "name": "hint", "hint_text": "字段的详细说明，鼠标悬停时显示", "hint_text_font": { "name": "Microsoft YaHei", "size": 14, "style": "normal" } }
{ "type": "drop_down_button", "name": "menu", "text": "{{menu_text}}", "expanded": "{{menu_open}}" }
{ "type": "flex_spacer" }
{ "type": "spacer", "height": 12 }
```

| 类型 | 必填 | 说明 |
|---|---|---|
| `text` / `label` | `text` | 单行文字；`style`：`normal`（缺省）/ `muted` / `title` |
| `text_block` | `text` | 多行文字；`auto_wrap` 缺省 `true`，`max_lines` 缺省 `0`（不限），`ellipsis` 缺省 `true` |
| `text_button` / `button` | `name`、`text` | `name` 是 `AppEvent::RegionClicked` 收到的区域名 |
| `text_edit` | `name` | 单行编辑框；`text` 为初始文本，`text_type` 选择文本类型（见下表） |
| `text_box` | `name` | 多行编辑框；`height` 缺省 80，`auto_wrap` 可绑定 |

`text_edit` / `text_box` 还支持这些外观 / 行为属性：

| 属性 | 缺省 | 说明 |
|---|---|---|
| `text_type` | `0` | 仅 `text_edit`：`0` 纯文本（接受任何文字，不接受 emoji）/ `1` 数值（数字、最左侧负号、最多一个小数点）/ `2` 密码（ASCII 字母数字与半角标点，显示为 `*`，禁止复制剪切粘贴）/ `3` 富文本（纯文本 + emoji）；数值与密码关闭输入法 |
| `integer_range` | — | 仅 `text_edit`：`[min, max]`，只允许 0-9 整数并限制上限；优先于 `text_type` |
| `font_family` | — | 编辑框字族名；缺省跟随 `FontSlot` / 主题。首次出现时自动加载系统字体 |
| `ligature` | `false` | 是否启用 `liga` / `clig` / `calt`。多行 `text_box` 始终按它生效；单行 `text_edit` 只对 `text_type = 0/3` 生效 |
| `read_only` | `false` | 只读：可聚焦、选择、复制、移动光标，不能修改正文 |
| `placeholder` | 空 | 正文与组合串都为空时显示的提示文字 |
| `max_length` | 不限 | 按 grapheme 计算的最大长度 |
| `keep_selection_on_blur` | `false` | 取消焦点时是否保留选中文本；`false` 时取消选中、只留光标 |
| `selection_background` | 主题高亮色 | 选中文本的背景色，`#AARRGGBB` 或 `#RRGGBB` |
| `selection_color` | 白色 | 选中文本的字色，`#AARRGGBB` 或 `#RRGGBB` |
| `opacity` | `1.0` | 整个编辑框（边框 / 背景 / 文字 / 光标）的不透明度，`0.0` - `1.0` |
| `line_spacing` | `6` | 多行编辑框的行间额外间距，**物理像素**；按窗口 DPI 换算成点 |
| `radio_button` | `name` | 单选按钮；`group` / `index` 分组，`value` 是 bool 或 bool 绑定 |
| `check_box` | `name` | 复选框；`value` 是 bool 或 bool 绑定 |
| `switch` | `name` | 开关；`value` 是 bool 或 bool 绑定 |
| `numeric_slide_rail` | `name` | 数值滑轨；`minimum` / `maximum` / `value`，`value` 可绑定数字 |
| `button_slide_rail` | `name`、`list` | 横向文字按钮滑轨；`list` 是非空字符串数组，`selected` 缺省 0，点击派发 `LayoutEvent::ButtonSlideRailSelectedIndexChanged` |
| `hint_box` | `name`、`hint_text` | 17 物理像素圆形提示图标；鼠标悬停时在图标旁显示 `hint_text` 的提示小窗（220ms 淡入 / 淡出）。`hint_text_color` 覆盖提示文本颜色；`hint_text_font` 是字体对象 `{ name, size, style }`（`style`：`normal` / `bold` / `italic` / `bold_italic`）；`shape_color` 可选，缺省 `#FF333333` |
| `drop_down_button` | `name`、`text` | 下拉按钮；`width`、`editable`，`expanded` 可绑定 bool |
| `flex_spacer` | — | 把同一行后续控件推到右侧 |
| `spacer` | — | `width` / `height` 缺省 0 |

`button_slide_rail` 只支持横向排列；`list` 必须是非空字符串数组。每个文本项目都可单击，
`AppLayout` 更新内部选中项并派发 `LayoutEvent::ButtonSlideRailSelectedIndexChanged { name, selected_index }`。
指针停在滑轨上时滚轮也交给滑轨（`AppEvent::ButtonSlideRailWheel`），优先于外层滚动容器。

`hint_box` 的图标固定按 **17 物理像素**绘制，`hint_text` 支持 `{{...}}` 文本绑定；鼠标进入圆形区域时
创建一个只有 `text_block` 的辅助窗口，窗口尺寸按 `hint_text` / `hint_text_font` 自动计算，220ms
淡入，离开后 220ms 淡出并销毁。辅助窗口优先放在图标下方，空间不够翻到上方，并夹进图标所在显示器
的工作区；主窗口移动时跟随图标。

颜色字段都可以在节点上覆盖主题：`border_color`、`back_color`、`slider_color`、
`selected_item_color`、`normal_item_color`；值支持 `#RRGGBB` / `#AARRGGBB`。
`slider_color` 缺省跟随 `border_color`。

单行 `text_edit` 的总高度由所选字体的行高决定：行高 + 上下各一份「边框宽度 + 圆角半径」；
`text_box` 仍用 `height` 指定总高度，文本类型固定为富文本（接受 emoji）。

样式（颜色、字号、圆角、按钮底色）来自应用当前的 `view::Theme`；JSON 只管结构与内容，
所以同一份界面可以直接跑深色 / 浅色主题。`value` / `expanded` / `auto_wrap` / `visible` /
`scrollable_page.height` 这类 bool / 数字字段既可以直接写值，也可以写 `{{path}}` 从每帧
data 里取；`text` 字段同理。

### 3.3 列表盒 `list_box`

```json
{
  "type": "list_box",
  "name": "recent",
  "height": 160,
  "selected": 0,
  "items": [
    "纯文字行",
    { "title": "带说明的行", "detail": "右侧说明", "action": "row-detail" }
  ],
  "subpage": "pages/recent-row.json"
}
```

| 字段 | 缺省 | 说明 |
|---|---|---|
| `name` | 必填 | 控件名，同时是滚动目标名 |
| `height` | 160 | 视口高度（点） |
| `items` | 必填 | 字符串或 `{ title, detail?, action? }`；也是行模板的每行数据 |
| `selected` | 无 | 初始选中行 |
| `subpage` | 无 | 行模板文件；每行按模板排版，行高自动 |

- `action` 不写时，行动作自动是 `列表名#行下标`（如 `recent#0`），点击后会更新选中行并抛
  `LayoutEvent::ListSelected`；写了 `action` 时仍会更新选中行，同时应用也会收到该
  `AppEvent::RegionClicked(action)`。
- 行标题 / 说明支持 `{{...}}`；选中行与滚动偏移由 `AppLayout` 跨帧保存。
- 写 `subpage` 时，行模板里可以写 `{{title}}` / `{{detail}}` / `{{action}}` / `{{index}}`
  以及全局 data；行高由模板内容自动撑开，选中 / 悬停背景和整行点击仍由 `list_box` 处理。

### 3.4 可滚动页面 `scrollable_page`

```json
{
  "type": "scrollable_page",
  "name": "settings-page",
  "height": 360,
  "gap": 8,
  "padding": 4,
  "subpage": "pages/settings-page.json"
}
```

| 字段 | 缺省 | 说明 |
|---|---|---|
| `name` | 必填 | 控件名，同时是滚动目标名 |
| `height` | 200 | 视口高度；数字 / 百分比 / `"auto"` / `{{path}}` |
| `padding` | 0 | 客户区以内的内容留白 |
| `gap` | 主题值 | 子节点间距 |
| `client_gap` | 主题值 | 客户区与控件边界的间隙 |
| `scrollbar` | `true` | 是否显示右侧滚动条 |
| `visible` | `true` | 可见性；bool 或 `{{path}}` bool 绑定；`false` 时不建控件，只留 0×0 占位 |
| `subpage` | **必填** | 绑定一个独立的子页面 JSON 文件；路径相对当前布局文件 |

滚动偏移由 `AppLayout` 跨帧保存，窗口壳的滚轮 / 拖动直接写这份状态。

**强制规则**：`scrollable_page` / `list_box` 这类页面容器**不允许写 `children`**；页面内容必须放到独立 JSON 文件里，用 `subpage` 绑定。

- `scrollable_page.subpage` 指向该页面的内容布局；子页面根节点自动占满容器宽度；
- `list_box.subpage` 指向**一行**的模板文件，按 `items` 重复；每行数据在全局 data 上额外带
  `title` / `detail` / `action` / `index`；行高按模板内容自动计算，选中 / 悬停背景与整行点击
  `action` 仍由 `list_box` 负责（模板内部控件的交互暂不接入）；
- `AppLayout::load` 会按文件相对路径递归加载 `subpage`；`include_str!` 内嵌的 demo 用
  `AppLayout::parse_with_sources` 提供 `subpage` 路径到文本的映射；
- 同一节点同时写 `children` 和 `subpage` 会直接报错。

### 3.5 下拉框 `combo_box`

```json
{
  "type": "combo_box",
  "name": "theme",
  "items": ["浅色", "深色"],
  "selected": 0,
  "placeholder": "请选择",
  "width": 220,
  "editable": false
}
```

| 字段 | 缺省 | 说明 |
|---|---|---|
| `name` | 必填 | 按钮区域名 |
| `items` | 必填 | 字符串数组，支持 `{{...}}` |
| `selected` | 无 | 初始选中项 |
| `placeholder` | 空串 | 未选中时的按钮文字 |
| `width` | 220 | 按钮宽度（点） |
| `editable` | `false` | 可输入过滤 |
| `max_list_height` | 240 | 弹出列表最大高度（点） |

选择变化抛 `LayoutEvent::ComboChanged`，提交的新文字（选中项或可编辑输入）抛
`LayoutEvent::ComboTextChanged`。弹出列表是独立的辅助窗口，由 `AppLayout` 管理。

### 3.6 日期框 `calendar_box`

```json
{
  "type": "calendar_box",
  "name": "date",
  "selected": "2026-11-15",
  "placeholder": "请选择日期",
  "width": 220
}
```

| 字段 | 缺省 | 说明 |
|---|---|---|
| `name` | 必填 | 按钮区域名 |
| `selected` | 无 | 初始选中日期，`yyyy-MM-dd` |
| `placeholder` | 空串 | 未选中时的按钮文字 |
| `width` | 220 | 按钮宽度（点） |
| `month_mode` | `false` | 初始是否进入月份模式；辅助窗口标题可点击切换 |

今天标记是只读的，始终取系统当前日期，JSON 不提供 `today` 字段。

选择变化抛 `LayoutEvent::CalendarChanged`；日期非法时加载直接报错。

### 3.7 表格 `table`

```json
{
  "type": "table",
  "columns": [100, "1fr", "50%", "auto"],
  "header": ["名称", "说明", "状态", "备注"],
  "rows": [
    ["甲", "第一行", "正常", "—"],
    [{ "text": "跨两列的整行内容", "span": 2, "style": "muted" }]
  ],
  "row_gap": 0,
  "cell_padding": 4,
  "header_background": true,
  "separator": true,
  "full_width": true
}
```

| 字段 | 缺省 | 说明 |
|---|---|---|
| `columns` | `["1fr"]` | 列宽：数字 = 固定点；`"1fr"` = 分数；`"50%"` = 百分比；`"auto"` = 内容宽 |
| `header` | 无 | 表头单元格数组 |
| `rows` | 必填 | 二维单元格数组 |
| `row_gap` | 0 | 行间距 |
| `padding` | 0 | 表格外框内边距 |
| `cell_padding` | 4 | 单元格内边距 |
| `header_background` | `true` | 表头是否用主题 `surface_alt` 底色 |
| `separator` | `true` | 数据行之间是否画分隔线 |
| `full_width` | `true` | 是否自动 `set_width_percent(1.0)` |

单元格可以是字符串，也可以是 `{ text, style?, span? }`；表头单元格未写 `style` 时按
`muted` 绘制，数据单元格未写时按 `normal` 绘制。单元格文字支持 `{{...}}`。

### 3.8 后端扩展节点 `custom`

```json
{ "type": "custom", "name": "p0-canvas" }
```

这是画布 / 动态内容的例外：JSON 只留位置与名字，Rust 侧在加载后用
`AppLayout::register_custom(name, |view, theme, data, name| { ... })` 注册构建器。
普通控件不要走 `custom`；只有 `self_drawing_panel` 这类无法用 JSON 表达的内容才用它。

### 3.9 窗口内浮层 `active_panel`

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

| 字段 | 必填 | 缺省 | 说明 |
|---|---|---|---|
| `name` | 是 | — | 面板名，同时是子页面控件名的前缀；全页唯一 |
| `src` | 是 | — | 子页面 JSON，相对当前布局文件（`parse_with_sources` 用键值表） |
| `title` | 否 | 子页面 `window.title` | 标题栏文字，再退回 `name`；支持 `{{...}}` 绑定 |
| `x` / `y` | 否 | 24 | 相对**窗口内容区**的左上角（点）；嵌套面板相对父面板内容区 |
| `width` / `height` | 否 | 360 / 260 | 初始展开尺寸（点），会先夹到 min / max |
| `min_width` / `min_height` | 否 | 160 / 80 | 缩放下限（点） |
| `max_width` / `max_height` | 否 | 不限 | 缩放上限（点）；小于 min 直接报错 |
| `collapsed` | 否 | `false` | 初始是否收缩成胶囊 |

- 标题栏只有收缩减号，不提供关闭按钮。
- `active_panel` 必须直接放在页面根节点下；放进 `panel` / `stem` 里整份布局报错。
- 子页面是一个独立 `AppLayout` 实例：`window` 忽略，`data` 与父页面共享；
  控件名、radio group、列表 action、`custom` 名统一加 `"{name}/"` 前缀；
  `subpage(name)` / `subpage_mut(name)` 拿到实例，公开 API 接受子页面里的本地名字。
- 展开面板与胶囊**始终在当前窗口最顶层**，按最近按下的顺序叠放，遮挡下层普通控件；
  标题栏拖动移动，四边 / 四角缩放（带缩放光标），拖动时吸附窗口与其他面板边缘；
  拖到左右 / 顶部边缘释放会停靠成半屏 / 铺满内容区；
  点右上角减号收缩，点胶囊右侧加号展开并恢复收缩前的宽高。
- 面板与胶囊共用圆角边框。
- 停靠 / 展开 / 收缩有 160ms 视觉过渡；展开时先展开外框，结束后再填充内容，内容用 140ms 淡入；
  拖动与拖角缩放跟手，不做延迟动画。
- 子页面内容超出面板时在面板内滚动（滚轮与滚动条），不撑开面板。
- 子页面里可以再放 `active_panel`：嵌套面板画在父面板内容区里，跟随父内容裁剪 / 滚动，
  不会提升到窗口顶层；坐标与指针事件都相对父面板内容区。
- 文本编辑宿主是独立子窗口：被面板盖住的宿主整块隐藏；面板内容里的宿主也会被更高层面板隐藏，
  避免编辑框漏在浮层之上。
- 面板高度**不按内容自动撑开**：内容超出时在面板内滚动，这是有意的固定尺寸设计。

相关 API / 事件：

```rust
layout.active_panel_rect("settings");                 // Option<(x, y, width, height)>
layout.set_active_panel_rect("settings", (x, y, w, h));
layout.active_panel_collapsed("settings");           // Option<bool>
layout.set_active_panel_collapsed("settings", true);
layout.active_panel_visible("settings");             // Option<bool>
layout.set_active_panel_visible("settings", true);
layout.subpage("settings");                          // Option<&AppLayout>
layout.add_active_panel(ActivePanelOptions::new("settings", "settings.json"))?;
layout.remove_active_panel("settings");              // bool
layout.panel_snapshot();                             // PanelLayoutSnapshot
layout.apply_panel_snapshot(&snapshot);

LayoutEvent::ActivePanelChanged { name, x, y, width, height, collapsed }
LayoutEvent::ActivePanelLayerChanged { name }
```

`PanelLayoutSnapshot` 包含 `order`（绘制顺序）、`panels`（完整名字 → 位置 / 尺寸 / 收缩 / 可见性）
与 `subpages`（每个面板子页面的递归快照）；可以直接 `serde_json` 落盘，应用自己决定文件位置。

## 4. 状态归属、生命周期与事件

### 4.1 状态归属

| 状态 | 归属 | 通道 |
|---|---|---|
| 滚动偏移、滚动条拖动、弹出窗、动画 | `AppLayout` | 内部状态，不进 data |
| `list_box` 选中、ComboBox 选中 / 文字、CalendarBox 日期 | `AppLayout` | `LayoutEvent` + getter / setter |
| ActivePanel 位置 / 尺寸 / 收缩 / 可见性 / 滚动、子页面实例 | `AppLayout` | `LayoutEvent` + getter / setter / `subpage` |
| `text_edit` / `text_box` 文本 | 后端 | data 绑定 + `LayoutEvent::TextChanged` |
| radio / check / switch / slide | 后端 | data 绑定 + `AppEvent` |
| 原始 `drop_down_button` 的 text / expanded | 后端 | `text` 走 `LayoutEvent::TextChanged`（`name/edit`），`expanded` 走 `AppEvent` |

- 复合控件（列表、可滚动页面、ComboBox、CalendarBox）自己维护滚动 / 选中 / 弹窗状态；
- 低层输入控件保持受控，不在 `AppLayout` 里再存一份值；
- 原始 `drop_down_button` 是低层控件，`expanded` 由后端 data 控制；ComboBox / CalendarBox
  才是自管理辅助窗口的复合控件。

### 4.2 每帧生命周期

`AppLayout::update(ctx)` 一次完成同步、事件分发和事件收集：

```rust
fn update(&mut self, ctx: &mut Context) {
    let layout_events = self.layout.update(ctx);
    for event in ctx.events() {
        // 应用自己的后端逻辑照常处理事件。
    }
    for event in layout_events {
        match event {
            LayoutEvent::ListSelected { name, index } => { /* ... */ }
            LayoutEvent::ComboChanged { name, index } => { /* ... */ }
            LayoutEvent::ComboTextChanged { name, text } => { /* ... */ }
            LayoutEvent::CalendarChanged { name, date } => { /* ... */ }
            LayoutEvent::ActivePanelChanged { name, x, y, width, height, collapsed } => { /* ... */ }
        }
    }
}
```

- 普通应用只调 `update`；`sync` / `handle` / `take_events` 保留给需要拆开流程的场景；
- 需要读当前值用 `list_selected(name)` / `combo_selected(name)` / `combo_text(name)` /
  `calendar_selected(name)` / `calendar_month_mode(name)`；子页面实例用同名 API 或
  `subpage(name)` / `subpage_mut(name)`；
- 需要从后端改选中项或月份模式用 `set_list_selected` / `set_combo_selected` /
  `set_calendar_selected` / `set_calendar_month_mode`（找不到控件时返回 `false`）；
- ActivePanel 用 `active_panel_rect` / `set_active_panel_rect` /
  `active_panel_collapsed` / `set_active_panel_collapsed` / `active_panel_visible` /
  `set_active_panel_visible`；运行时增删用 `add_active_panel` / `remove_active_panel`；
  拖动 / 缩放结束与展开 / 收缩都会发一次 `ActivePanelChanged`；
- `popup_open()` 可用于 ESC 等全局按键前判断是否有下拉框 / 日历打开，子页面里的弹窗也计入；
- **辅助窗口是控件内置布局**：`combo_box` / `calendar_box` 的 JSON 只声明按钮、选项 / 日期与
  必要尺寸，不写第二份弹窗布局；应用也不需要在 Rust 里再搭一个弹窗 `View`；
- 多个下拉式辅助窗口互斥由 `AppLayout::update` 内部处理，不需要应用自己关另一个。

`Application::view` 仍然只准备数据和调用 `build`：

```rust
let data = json!({ "user": self.user });
self.layout.build(&mut view, &theme, &data, ctx.is_maximized());
```

## 5. 数据绑定与校验

- 文本字段支持 `{{path.to.value}}`，路径按 `.` 取对象字段，数字下标取数组元素；
- bool / 数字字段（`value` / `expanded` / `auto_wrap` / `visible` / `scrollable_page.height` 等）也支持同样的绑定；
- 值来自 `build` 每帧传入的 `serde_json::Value`；
- 不支持表达式、函数调用或嵌套 `{{}}`。

绑定**默认严格**：

- 文本绑定要求字符串，bool 绑定要求布尔值，数字绑定要求数字；缺失或类型错误都算错误；
- 启动 / 测试可调用：
  ```rust
  layout.validate_data(&data)?;
  ```
  一次返回全部 `BindingError`；
- `build` 在 debug 构建里会做同样校验并断言；release 记录 `tracing::error!` 后继续绘制；
- JSON 里未知字段直接报错，不会静默忽略；
- `list_box` / `scrollable_page` / `combo_box` / `calendar_box` / `active_panel` / `custom`
  的名字必须唯一。

demo 的 data 用 `#[derive(Serialize)]` 结构体生成，再由测试调用 `validate_data`，避免手写
`json!` 时字段名和 JSON 绑定对不上。

按状态切换文字、按钮标签时，由 Rust 改变量再传入 data，不需要改 JSON 结构。

## 6. 与完整页面树的关系

本文件描述的是**应用侧布局子集**：容器 / 基础控件 / 列表盒 / 可滚动页面 / 下拉框 /
日期框 / 表格 / `active_panel` 浮层，足够搭普通设置页、表单和工具面板。完整 v2 页面树（flex / linear / grid /
responsive、子页面、数据上下文、状态值等）见 [`ui-layout.md`](ui-layout.md)；
它目前由脚本侧使用，应用宿主的 JSON 加载器还没有接全部节点类型，遇到不支持的节点会明确报错。

## 7. 约定

- **基本规则**：应用界面设计尽可能由 JSON 文件实现；Rust 文件只保留状态、事件与交互逻辑。
- **一个页面的布局写在一个 JSON 文件里**，不按控件 / 区域拆成多份；当前 `AppLayout` 的一个 JSON 对应一个窗口的根页面。
- 多窗口分别加载各自的布局文件；一个 JSON 文件对应一个窗口 / 一个页面。
- 建议对应这个页面的后端逻辑文件与布局文件**同名（不含后缀）**：`cloud-ui.json` ↔ `cloud-ui.rs`；
  目录可以不同，但文件主名保持一致。
- 控件 `name` 必须非空；应用按它处理 `RegionClicked` / `TextChanged`。
- 复合控件的滚动 / 选中 / 展开状态由 `AppLayout` 保存；低层输入值由后端 data 控制；
  后端不要再另存一份复合控件的界面状态。
- 绑定默认严格：缺失、类型错误、未知字段、状态控件重名都在加载 / 构建时报错。
- 布局文件只描述界面，不写事件处理、不写业务状态。
- 修改 JSON 不需要改 Rust 代码；只有新增节点类型 / 绑定语义才需要扩展加载器。
- 加载器缺节点类型时补加载器，不要为了绕过一个字段把整页退回 Rust 手搭 `View`。
- `custom` 节点只用于画布 / 动态内容；普通控件应补成内置节点类型。
- 例外：库内部控件测试、渲染 / 画布级原型、动态内容暂无法用 JSON 表达的部分；
  例外应尽量局限在测试或临时原型里。
