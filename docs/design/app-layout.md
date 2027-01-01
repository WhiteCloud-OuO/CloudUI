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
    "corner_radius": 8,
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
| `corner_radius` | 8 | 窗口圆角（点） |
| `background` | 主题 `background` | 整窗背景色（标题栏透明叠在它上面）；`#RRGGBB` / `#AARRGGBB` |
| `show_close` | **必填** | 是否显示关闭按钮 |
| `show_maximize` | **必填** | 是否显示最大化 / 还原按钮 |
| `show_minimize` | **必填** | 是否显示最小化按钮 |
| `allow_resize` | **必填** | 是否允许鼠标拖拽窗口边缘改变尺寸 |
| `use_window_animation` | `false` | 是否启用窗口高度动画：出现 1 → 目标高度，关闭前 → 1 再销毁 |
| `window_animation_time` | `220` | 高度动画时长（毫秒，1–60000 的整数），出现与收起共用 |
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

`window()` 会把它们转成 `WindowOptions`；其余窗口选项（首帧可见界面位置、位置记忆、托盘、蒙版、渲染设置）仍由 Rust 侧设置。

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
{ "type": "panel", "padding": 16, "background": "surface", "radius": 6, "border_width": 1, "border_color": "divider", "children": [] }
```

| 类型 | 说明 |
|---|---|
| `page` / `stem` | 无外观的布局分组；`layout.type` 为 `flex` / `responsive` / `grid` |
| `panel` | 有底色 / 圆角 / 可选边框的面板；`padding`、`background`、`radius`、`border_width`、`border_color` 可覆盖主题缺省，子节点按纵向排列（间距 8） |

`panel` 的颜色字段支持主题 token（`surface` / `card` / `divider` / `border` 等）或 `#RRGGBB` / `#AARRGGBB`；`border_width` 缺省 `0`（不画边框），按物理像素解释（正数至少 1px，不随 DPI 缩放），边框只包围这一层面板，不影响子控件。

`page` 本身就是根 `stem`，必须有 `children`。`panel` 本身固定纵向布局；需要自定义方向 / 网格时在 `panel` 里放一个 `stem`。

根页面的高度会自动扣掉标题栏（`title_bar: true` 时），从标题栏下方开始排布，不会把窗口底部挤出裁剪区。根页面**不支持滚轮滚动**，也不会自动生成滚动视口；内容超出窗口时直接裁剪。需要滚动时，在根页面里显式放一个 `scrollable_page`，由它承担滚动和滚动条。`page.scroll` 仅为兼容旧 JSON 保留，已不改变行为。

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
| `visible` | bool 或 `{{path}}` bool 绑定，缺省 `true`；`false` 时整棵子树不建，不占尺寸、不产生 flex / grid 间距 |

`text_box` / `scrollable_page` 的 `height` 也按同一规则解析，旧数字写法保持不变，另支持百分比、`"auto"` 和 `{{path}}`。

`visible` 是所有流式节点的通用字段（`active_panel` 例外，它用 `set_active_panel_visible` 控制）。
绑定按每帧 data 解析；隐藏节点不参与布局，也不会留下占位节点。

`enabled` 是交互控件的通用“是否可操作”字段，支持 bool 或 `{{path}}` bool 绑定，缺省 `true`。
目前由 `radio_button` / `check_box` / `switch` / `numeric_slide_rail` / `drop_down_button` /
`combo_box` / `calendar_box` 解释；禁用后控件转灰、不产生命中区域，已展开的辅助窗口会收起。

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

**自动列网格**：`columns` 留空、只给 `min_item_width` 时，按容器宽度算列数、每列等宽（至少 1 列，最多每格一个），窗口变窄自动减少列数：

```json
{
  "type": "stem",
  "layout": { "type": "grid", "min_item_width": 130, "gap": 6 },
  "children": [
    { "type": "check_box_with_label", "name": "fuzzy-0", "text": "zh / z", "value": "{{fuzzy.0}}" },
    { "type": "check_box_with_label", "name": "fuzzy-1", "text": "ch / c", "value": "{{fuzzy.1}}" }
  ]
}
```

- `columns`（含 `"auto"`）与 `min_item_width` 只能给一个：显式轨道按轨道排，自动列按最小列宽算；
- 带标签的复选框 / 单选框 / 开关放进这种网格时，标签会按单元格剩余宽度截断成“…”，不会顶到下一列；
- 单元格宽度足够时标签按原样显示，不额外留省略号。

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
{ "type": "loading_bar", "value": "{{progress}}", "width": 200 }
{ "type": "loading_bar", "style": "bounce", "value": "{{progress}}", "width": 200 }
{ "type": "text_button", "name": "styled", "text": "花体", "font_size": 15, "background": "surface_alt", "text_color": "text", "selected": "{{style_selected.0}}", "selected_background": "accent", "selected_text_color": "accent_text" }
{ "type": "button_slide_rail", "name": "nav", "list": ["输入", "候选", "词库"], "selected": 0, "width": "100%", "height": 44, "padding": 3, "gap": 2, "radius": 4 }
{ "type": "tile_grid", "name": "glyphs", "items": "{{glyphs}}", "grid_width": 456, "grid_height": 403, "tile_size": 28, "padding": 12 }
{ "type": "hint_box", "name": "hint", "hint_text": "字段的详细说明，鼠标悬停时显示", "hint_text_font": { "name": "Microsoft YaHei", "size": 14, "style": "normal" } }
{ "type": "drop_down_button", "name": "menu", "text": "{{menu_text}}", "expanded": "{{menu_open}}" }
{ "type": "image", "src": "preview.png", "width": 240 }
{ "type": "flex_spacer" }
{ "type": "spacer", "height": 12 }
```

| 类型 | 必填 | 说明 |
|---|---|---|
| `text` / `label` | `text` | 单行文字；`style`：`normal`（缺省）/ `muted` / `title` |
| `text_block` | `text` | 多行文字；`auto_wrap` 缺省 `true`，`max_lines` 缺省 `0`（不限），`ellipsis` 缺省 `true` |
| `text_button` / `button` | `name`、`text` | 点击派发 `LayoutEvent::ButtonClicked { name }`（同时保留 `RegionClicked`）；`enabled` 缺省 true，禁用后转灰且不进入焦点顺序。还支持 `font_size`（> 0）、`background` / `hover_background` / `text_color` / `hover_text_color`、`selected`（bool 或绑定）、`selected_background` / `selected_text_color`；颜色字段支持主题 token 与 `#RRGGBB` / `#AARRGGBB`，未写的沿用 `Theme::button()`，`selected == true` 时用选中配色 |
| `text_edit` | `name` | 单行编辑框；`text` 为初始文本，`text_type` 选择文本类型（见下表） |
| `text_box` | `name` | 多行编辑框；`height` 缺省 80，`auto_wrap` 可绑定，`tab_key_function` 控制 Tab 行为 |

`text` / `label` / `text_block` 还支持这些样式覆盖（`style` 是基础，其他字段覆盖它）：

| 字段 | 说明 |
|---|---|
| `color` | 主题色 token：`text` / `muted` / `accent` / `accent_text` / `background` / `surface` / `surface_alt` / `border` / `danger` / `warning` / `card` / `divider`，或 `#RRGGBB` / `#AARRGGBB`，也可写 `{{path}}` 绑定到同样写法的字符串 |
| `size` | 字号（点），必须大于 0；可写数字或 `{{path}}` 绑定 |
| `weight` | 字重 100–900；`label` 非 400 时走 `StyledText` 输出 |
| `italic` | 是否斜体 |
| `font_family` | 字体名；缺省跟随 `style` / 主题；可写 `{{path}}` 绑定 |
| `line_spacing` | 仅 `text_block`：行间额外间距（点） |

示例：

```json
{ "type": "label", "text": "缺少本地模型", "color": "danger", "weight": 600 }
{ "type": "text_block", "text": "免责声明", "color": "warning", "weight": 700, "line_spacing": 4 }
```

`text_edit` / `text_box` 还支持这些外观 / 行为属性：

| 属性 | 缺省 | 说明 |
|---|---|---|
| `text_type` | `0` | 仅 `text_edit`：`0` 纯文本（接受任何文字，不接受 emoji）/ `1` 数值（数字、最左侧负号、最多一个小数点）/ `2` 密码（ASCII 字母数字与半角标点，显示为 `*`，禁止复制剪切粘贴）/ `3` 富文本（纯文本 + emoji）；数值与密码关闭输入法 |
| `integer_range` | — | 仅 `text_edit`：`[min, max]`，只允许 0-9 整数并限制上限；优先于 `text_type` |
| `font_family` | — | 编辑框字族名；缺省跟随 `FontSlot` / 主题。首次出现时自动加载系统字体 |
| `ligature` | `false` | 是否启用 `liga` / `clig` / `calt`。多行 `text_box` 始终按它生效；单行 `text_edit` 只对 `text_type = 0/3` 生效 |
| `accessibility` | `"full"` | 可接触性：`"full"` 完全（可读可写可操作）/ `"read_only"` 只读（可聚焦、选择、复制、移动光标，不能修改正文）/ `"disabled"` 禁用（不进入焦点顺序、不响应鼠标、文字与边框转灰）。可直接写枚举名，也可写 `{{path}}` 绑定到同样取值的字符串 |
| `placeholder` | 空 | 正文与组合串都为空时显示的提示文字 |
| `max_length` | 不限 | 按 grapheme 计算的最大长度 |
| `keep_selection_on_blur` | `false` | 取消焦点时是否保留选中文本；`false` 时取消选中、只留光标 |
| `background` | 主题内底色 | 仅 `text_edit`：编辑框内部填充色，主题 token 或 `#RRGGBB` / `#AARRGGBB` |
| `selection_background` | 主题高亮色 | 选中文本的背景色，`#AARRGGBB` 或 `#RRGGBB` |
| `selection_color` | 白色 | 选中文本的字色，`#AARRGGBB` 或 `#RRGGBB` |
| `opacity` | `1.0` | 整个编辑框（边框 / 背景 / 文字 / 光标）的不透明度，`0.0` - `1.0` |
| `line_spacing` | `6` | 多行编辑框的行间额外间距，**物理像素**；按窗口 DPI 换算成点 |
| `tab_key_function` | `focus` | 仅 `text_box`：Tab 键行为。`focus` 切换焦点到下一个控件；`insert` 在光标插入点插入制表符（Tab / Shift+Tab 都插入）；`indent` 光标所在段落向右缩进 / `Shift+Tab` 向左缩进，有选区时作用于所有相交段落。`insert` / `indent` 下 Tab 不再切换焦点 |
| `radio_button` | `name` | 单选按钮；`group` / `index` 分组，`value` / `enabled` 是 bool 或 bool 绑定 |
| `check_box` | `name` | 复选框；`value` / `enabled` 是 bool 或 bool 绑定 |
| `switch` | `name` | 开关；`value` / `enabled` 是 bool 或 bool 绑定 |
| `check_box_with_label` | `name`、`text` | 复选框 + 静态文字；`text` 是标签，样式字段与 `label` 相同；整行可点击切换，标签本身不产生事件。`value` / `enabled` 是 bool 或 bool 绑定；`gap` 缺省 8。行宽不够时标签截断成“…”，不会压到旁边的控件 |
| `radio_button_with_label` | `name`、`text` | 单选按钮 + 静态文字；`group` / `index` / `value` / `enabled` 同 `radio_button`，整行可点击选中；标签同样按可用宽度截断 |
| `switch_with_label` | `name`、`text` | 开关 + 静态文字；`value` / `enabled` 同 `switch`，整行可点击切换；标签同样按可用宽度截断 |
| `numeric_slide_rail` | `name` | 数值滑轨；`minimum` / `maximum` / `value`，`value` 可绑定数字，`enabled` 可绑定 bool |
| `loading_bar` | — | 静态加载条（详见 3.14）；`style`：`progress`（缺省，滑块左对齐随 `value` 变宽）/ `bounce`（固定宽度滑块左右往返，`value == 100` 停成满条）；`value` 为 0–255 的整数（超过 100 自动按 100），可写 `{{path}}` 绑定；无命中区域、不进焦点顺序 |
| `button_slide_rail` | `name`、`list` | 横向文字按钮滑轨；`list` 是非空字符串数组，`selected` 缺省 0，`enabled` 缺省 true，`text_size` 可选（数字或绑定，大于 0，缺省取主题），`padding` / `gap` / `radius` / `thumb_inset` 可选（非负，缺省取主题）；点击派发 `LayoutEvent::ButtonSlideRailSelectedIndexChanged` |
| `tile_grid` | `name`、`items`、`grid_width`、`grid_height`、`tile_size` | 数据驱动方格（详见 3.13）；`items` 是项数组或 `{{path}}` 绑定，尺寸字段可写数字或绑定 |
| `hint_box` | `name`、`hint_text` | 17 物理像素圆形提示图标；鼠标悬停时在图标旁显示 `hint_text` 的提示小窗（220ms 淡入 / 淡出）。`hint_text_color` 覆盖提示文本颜色；`hint_text_font` 是字体对象 `{ name, size, style }`（`style`：`normal` / `bold` / `italic` / `bold_italic`）；`shape_color` 可选，缺省 `#FF333333` |
| `drop_down_button` | `name`、`text` | 下拉按钮；`width`（点，缺省 180）、`editable`，`enabled` / `expanded` 可绑定 bool |
| `image` | `src` 或 `name` | 静态位图；`src` 是相对当前布局文件的路径或 `{{path}}` 文本绑定，`name` 引用 `AppLayout::set_image` 注册的运行时位图。缺省按像素自然尺寸（按 DPI 折算成点），可用通用 `width` / `height` 覆盖；位图拉伸到节点矩形。支持 PNG / JPEG / BMP / GIF / WebP / TIFF / HEIF 等已接入解码器的格式 |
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

单行 `text_edit` 的总高度由所选字体的行高决定：行高 + 上下各一份“边框宽度 + 圆角半径”；
编辑框边框线宽按**物理像素**解释（缺省 1px，不随窗口 DPI 缩放），绘制时四边吸附到整像素，150% / 200% 下也保持同样粗细；
`text_box` 仍用 `height` 指定总高度，文本类型固定为富文本（接受 emoji）。

`text_box` 的 `tab_key_function` 控制 Tab 键：
`focus`（缺省）交给全局焦点顺序；`insert` 在插入点插入 `\t`；`indent` 按段落缩进 / 取消缩进。
`indent` 的缩进单位是 `\t`；取消缩进优先去掉行首一个 `\t`，否则最多去掉 4 个前导空格。
一次缩进 / 取消缩进是单独的撤销步骤。

样式（颜色、字号、圆角、按钮底色）来自应用当前的 `view::Theme`（目前只有浅色）；JSON 只管结构与内容。
控件高度也来自 `Theme`：`text_button` 用 `button_height`，`drop_down_button` / `combo_box` 用 `drop_down_height`；
单行 `text_edit` 用 `input_height`（`None` 时按字体行高 + 上下间隙自动算，多行 `text_box` 仍用显式 `height`）。
编辑框、文本按钮、SVG 扁平按钮、`list_box`、`text_list`、`scrollable_page`、`panel`、
`drop_down_button` 的外框圆角当前统一为 `6pt`（`CONTROL_RADIUS`）。
`value` / `expanded` / `enabled` / `auto_wrap` /
`visible` / `scrollable_page.height` 这类 bool / 数字字段既可以直接写值，也可以写 `{{path}}`
从每帧 data 里取；`text` 字段同理。

### 3.3 列表盒 `list_box`

```json
{
  "type": "list_box",
  "name": "recent",
  "height": 160,
  "multiple": true,
  "selected": [0, 2],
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
| `height` | 160 | 视口高度（点）；`max_visible_items` 为 0 时使用 |
| `max_visible_items` | 0 | 最多显示多少行；非 0 时忽略 `height`，按 `min(行数, 这个值)` 算高度 |
| `items` | 必填 | 字符串 / `{ title, detail?, action? }` 数组，或 `{{path}}` 绑定 data 里的数组 |
| `selected` | 无 | 初始选中行；单选写数字，复选写数字数组（去重并排序） |
| `multiple` | `false` | 是否复选：点击行切换该行，而不是替换整组选择 |
| `subpage` | 无 | 行模板文件；每行按模板排版，行高自动 |

- 单选模式点击行会替换当前选中行，并抛 `LayoutEvent::ListSelected { name, index }`。
- `list_box` / `text_list` 不接键盘切换 / 移动选中项；键盘只用于 Tab 进出，选择只由鼠标点击触发。
- 复选模式点击行会切换该行，并抛 `LayoutEvent::ListSelectionChanged { name, selected }`，
  `selected` 已排序；选中行可以同时有多行。
- **复选模式不再给选中行画整行底色 / 文字高亮**，只通过左侧复选框表达选中状态；悬停底色仍保留。
  复选框切换沿用 80ms 的填充 / 收回动画（与普通 `check_box` 同一套 `check_progress`）。
- `multiple: true` 时每行左侧自动显示复选框：选中行填主题强调色并画对勾，未选中行画边框；
  点击复选框或行内其它位置都会切换该行。复选框尺寸 / 左边距 / 与内容的间距来自
  `Theme::list_box` 的 `checkbox_size` / `checkbox_left` / `checkbox_gap`。
  横向滚动时复选框和行内容一起移动，不会固定压在文字上。
- `selected` 写了数组但没有 `multiple: true` 时会在解析期报错。
- `action` 不写时，行动作自动是 `列表名#行下标`（如 `recent#0`）；写了 `action` 时应用还会收到该
  `AppEvent::RegionClicked(action)`。无论哪种模式，点击行都会更新选中集合。
- 行标题 / 说明支持 `{{...}}`；选中行与滚动偏移由 `AppLayout` 跨帧保存。行背景（选中 / 悬停）的圆角统一为 `4pt`，右侧圆角不会被滚动条或内容层裁掉。
- `items` 也可以写成 `"{{path}}"`，每帧从 data 读取数组；数组元素是字符串或
  `{ title, detail?, action? }` 对象。绑定列表的 action 会在构建时登记，数据增减后自动更新。
- 写 `subpage` 时，行模板里可以写 `{{title}}` / `{{detail}}` / `{{action}}` / `{{index}}`
  以及全局 data；行高由模板内容自动撑开，选中 / 悬停背景和整行点击仍由 `list_box` 处理。
- **行模板只允许静态节点**：`label` / `text_block` / `image` / `panel` / `stem` / `spacer` /
  `flex_spacer`，可以带 `{{...}}` 文本与 `visible` 等数据绑定。按钮、开关、编辑框、下拉、
  颜色 / 字体框、嵌套 `list_box` / `scrollable_page` / `table` / `self_drawing_panel` / `custom`
  等交互或有状态的节点会在解析期报 `LayoutError`，避免出现“画出来但点不动”的假控件。
- 行模板内的所有元素都只负责显示，不参与鼠标 / 键盘交互；整行点击、选中与滚动由
  `list_box` 自己处理。需要行内按钮 / 开关时改用 `table`，或把每行直接放进 `scrollable_page`。
- 模板行的选中效果是行底色（以及圆角 / 悬停底色）；模板内文字 / 图片颜色保持原样，
  不会像纯文字行那样自动切换 `selection_text`。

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
| `subpage` | **必填** | 绑定一个独立的子页面 JSON 文件；路径相对当前布局文件 |

`scrollable_page` 也支持通用的 `visible` 字段（见 3.1.1）；`false` 时整页跳过，不留占位。

滚动偏移由 `AppLayout` 跨帧保存，窗口壳的滚轮 / 拖动直接写这份状态。

**滚动条统一规格**：`scrollable_page` / `list_box` / `text_list` / 多行 `text_box` 共用同一套滚动条：

- 厚度 `6pt`，轨道四边内缩 `2pt`，圆角 = 厚度一半；
- 轨道 `rgba(120,120,130,60)`，滑块 `rgba(160,160,175,160)`；
- 滑块最短长度 = 厚度 × 1.5；
- 轨道最大长度避开圆角：垂直 = 控件内部高度 - 4 - 圆角半径 × 2；水平 = 控件内部宽度 - 4 - 圆角半径 × 2；
  同时出现两条滚动条时再互相让位；
- 有水平滚动条时使用同样的厚度、颜色、内缩和圆角。

根页面不支持滚轮滚动，也不会绘制滚动条；只有显式 `scrollable_page` 容器会滚动并显示滚动条。

**强制规则**：`scrollable_page` / `list_box` 这类页面容器**不允许写 `children`**；页面内容必须放到独立 JSON 文件里，用 `subpage` 绑定。

- `scrollable_page.subpage` 指向该页面的内容布局；子页面根节点自动占满容器宽度；
- `list_box.subpage` 指向**一行**的模板文件，按 `items` 重复；每行数据在全局 data 上额外带
  `title` / `detail` / `action` / `index`；行高按模板内容自动计算，选中 / 悬停背景与整行点击
  `action` 仍由 `list_box` 负责。模板内部只允许静态节点，交互控件（按钮 / 开关 / 编辑框等）
  在解析期直接报 `LayoutError`，需要行内交互时改用 `table`；
- `AppLayout::load` 会按文件相对路径递归加载 `subpage`；`include_str!` 内嵌的 demo 用
  `AppLayout::parse_with_sources` 提供 `subpage` 路径到文本的映射；
- 同一节点同时写 `children` 和 `subpage` 会直接报错。

### 3.5 下拉框 `combo_box`

```json
{
  "type": "combo_box",
  "name": "options",
  "items": ["选项一", "选项二"],
  "selected": 0,
  "placeholder": "请选择",
  "width": 220,
  "editable": false
}
```

| 字段 | 缺省 | 说明 |
|---|---|---|
| `name` | 必填 | 按钮区域名 |
| `items` | 必填 | 字符串数组，或 `{{path}}` 绑定 data 里的字符串数组 |
| `selected` | 无 | 初始选中项 |
| `placeholder` | 空串 | 未选中时的按钮文字 |
| `width` | 220 | 按钮宽度（点） |
| `editable` | `false` | 可输入过滤 |
| `enabled` | `true` | bool 或 bool 绑定；禁用后按钮转灰、不产生命中区域 |
| `max_list_height` | 240 | 弹出列表最大高度（点）；`max_visible_items` 为 0 时使用 |
| `max_visible_items` | 0 | 弹出列表最多显示多少项；非 0 时按 `min(项数, 这个值)` 行算高度，忽略 `max_list_height` |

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
| `enabled` | `true` | bool 或 bool 绑定；禁用后按钮转灰、不产生命中区域 |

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

`row_template` 示例：

```json
{
  "type": "table",
  "columns": ["1fr", 80],
  "header": ["脚本", "操作"],
  "row_template": [
    { "type": "label", "text": "{{name}}" },
    { "type": "text_button", "name": "remove", "text": "移除" }
  ],
  "rows": "{{scripts}}"
}
```

data：

```json
{ "scripts": [ { "name": "示例脚本" }, { "name": "另一个脚本" } ] }
```

每行按模板建单元格；模板里的 `{{name}}` 只查当前行对象，不是全局 data。行内控件名仍会加上
`table.rows[row][col]/` 前缀（如 `table.rows[0][1]/remove`）。

| 字段 | 缺省 | 说明 |
|---|---|---|
| `columns` | `["1fr"]` | 列宽：数字 = 固定点；`"1fr"` = 分数；`"50%"` = 百分比；`"auto"` = 内容宽 |
| `header` | 无 | 表头单元格数组，或 `{{path}}` 绑定 data 里的单元格数组 |
| `rows` | 必填 | 二维单元格数组，或 `{{path}}` 绑定 data 里的二维数组；使用 `row_template` 时改为对象数组或绑定 |
| `row_template` | 无 | 行模板：一组单元格模板。`rows` 是对象数组时，每行按模板建单元格，模板里的 `{{...}}` 按该行对象解析；行内允许按钮 / 开关 / 编辑框 |
| `row_gap` | 0 | 行间距 |
| `padding` | 0 | 表格外框内边距 |
| `cell_padding` | 4 | 单元格内边距 |
| `header_background` | `true` | 表头是否用主题 `surface_alt` 底色 |
| `separator` | `true` | 数据行之间是否画分隔线 |
| `full_width` | `true` | 是否自动 `set_width_percent(1.0)` |

`table` 没有选中行 / 悬停行的渲染效果；需要行选择时在单元格里放 `check_box` / `radio_button`，需要悬停反馈时由应用自己用单元格内容或自定义节点表达。

单元格支持四种写法：

- 字符串：纯文字；
- `{ "text": "...", "style"?: "normal|muted|title", "span"?: N }`：带样式的文字 / 跨列；
- `{ "cell": [ …节点… ], "span"?: N }`：单元格里放任意节点（按钮、开关、编辑框、图片等），
  `cell` 也可以直接写单个节点对象；
- 直接写节点对象，如 `{ "type": "switch", "name": "on" }`：等价于 `cell` 只放一个节点，
  跨列请用上一种形式。

表头单元格未写 `style` 时按 `muted` 绘制，数据单元格未写时按 `normal` 绘制。单元格文字支持
`{{...}}`。嵌套节点名会自动加上单元格路径前缀（如 `table.rows[0][2]/remove`），避免多行同名
控件冲突；应用收到 `AppEvent::RegionClicked` 时按带前缀的名字匹配。

**集合绑定**：`list_box.items`、`combo_box.items`、`table.header`、`table.rows` 都可以写
`{{path}}` 指向 data 里的数组。每帧都会从 data 读取；校验要求路径存在、类型是数组、
元素形状正确。绑定列表的行 action 在构建时登记，数据变化后自动更新。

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

### 3.10 颜色框 / 字体框 `color_box` / `font_box`

```json
{
  "type": "color_box",
  "name": "theme-color",
  "color": "#FF33CCFF",
  "use_opacity": false
}
{
  "type": "font_box",
  "name": "ui-font",
  "family": "Microsoft YaHei",
  "size": 15,
  "bold": false,
  "light": false,
  "italic": true,
  "underline": false,
  "strike": false
}
```

- `color_box`：下拉式颜色按钮；点击打开 HSV 色盘 / 颜色预览 / RGB(A) 滑轨 / alpha 开关的辅助窗口。
  - `color`（或 `value`）可写 `#RRGGBB` / `#AARRGGBB` 或 `{{path}}`；缺省使用控件默认色。
  - `use_opacity` 是 bool 或 bool 绑定；`true` 时按钮显示 `#AARRGGBB`，辅助窗口显示 alpha 行。
- `font_box`：下拉式字体按钮；辅助窗口包含系统字体列表、字号、粗体 / 细体 / 斜体 / 下划线 / 删除线
  与示例文字预览。
  - `family` 支持 `{{path}}` 文本绑定；`size` 支持数字绑定；`bold` / `light` / `italic` /
    `underline` / `strike` 支持 bool 绑定。`light` 是细体，和 `bold` 互斥。
  - 未写的字段沿用 `QuickFontBox` 的初始选择（系统字体 + 15 号 + 斜体）。

状态与辅助窗口由 `AppLayout` 管理，不需要应用再写 `custom` 节点或手动 `register_custom`：

```rust
layout.color_box_color("theme-color");   // Option<Rgba>
layout.font_box_selection("ui-font");    // Option<FontSelection>
layout.popup_open();
layout.close_popups();

LayoutEvent::ColorChanged { name, color }          // color: Rgba
LayoutEvent::FontChanged { name, selection }       // selection: FontSelection
```

颜色 / 字体控件名和其它复合控件一样必须全页唯一；放进 `active_panel` 时名字会自动加面板前缀。

### 3.11 焦点与键盘

`AppLayout` 每帧按构建顺序收集可聚焦控件（按钮、文本编辑、单选 / 复选 / 开关、滑轨、
下拉 / 日期、列表、颜色 / 字体框）；隐藏或 `enabled == false` 的控件不进入顺序。

- `Tab` / `Shift+Tab`：按构建顺序循环，文本编辑和普通控件共用同一个焦点；
- `Space` / `Enter`：
  - 按钮发 `LayoutEvent::ButtonClicked { name }`，同时保留 `ControlActivated { name }`；
  - 复选 / 开关 / 单选发 `LayoutEvent::CheckBoxChanged` / `SwitchChanged` / `RadioButtonChanged`，
    同时保留 `ControlActivated`；
  - `combo_box` / `calendar_box` / `color_box` / `font_box` 直接打开 / 收起辅助窗口；
- 方向键：
  - 单选组内移动焦点并激活目标项；
  - `numeric_slide_rail` 发 `LayoutEvent::NumericSlideRailChanged { name, value }`，
    同时保留 `ControlStep { name, delta }`；
  - `button_slide_rail` 移动选中项并发 `ButtonSlideRailSelectedIndexChanged`；
- 鼠标点击普通控件会同步焦点；点击空白清除焦点；
- **CloudUI 不绘制键盘焦点框**：焦点状态只用于 Tab / 方向键 / Space / Enter 的路由和事件，
  视觉由控件自身的选中 / 悬停 / 编辑光标表达；
- 非文本焦点变化发 `LayoutEvent::FocusChanged { name, focused }`，文本编辑仍发
  `TextFocusChanged`。

鼠标和键盘现在都会为按钮 / 复选 / 开关 / 单选 / 数值滑轨发同一套结构化 `LayoutEvent`；
旧应用仍可继续用 `ControlActivated` / `ControlStep` 或原始 `AppEvent`，新代码建议只处理
`ButtonClicked` / `CheckBoxChanged` / `SwitchChanged` / `RadioButtonChanged` /
`NumericSlideRailChanged`。

节点可以写 `events` 表声明处理器名：`"events": { "clicked": "on_save", "text_changed": "on_title" }`。
`AppLayout` 只负责索引，不直接调用脚本；应用收到 `LayoutEvent` 后用
`layout.handler(control, "clicked")` 取到对应的处理器名，再决定怎么分发。事件名沿用旧脚本窗口的
`clicked` / `mouse_clicked` / `text_changed` / `selected_index_changed` / `value_changed` /
`focused` / `unfocused` / `key_pressed` 等写法。

焦点转移与滚动跳转：

```rust
layout.focus("theme-name");          // 按名字把焦点移到编辑框 / 控件
layout.blur();                       // 清掉文本 / 控件焦点并广播失焦事件
layout.scroll_offset("page-theme");  // 当前垂直偏移
layout.set_scroll_offset("page-theme", 320.0);
layout.scroll_by("page-theme", -40.0);
```

### 3.12 篮子 `basket`

```json
{
  "type": "basket",
  "name": "drop",
  "height": 160,
  "max_capacity": 1,
  "filter": ["txt", "md"],
  "border_color": "border",
  "border_width": 1,
  "border_dash": true,
  "fill_color": "surface",
  "text": "把文件拖到这里",
  "text_color": "muted",
  "text_font": { "name": "Microsoft YaHei", "size": 14, "style": "normal" },
  "events": { "files_dropped": "on_files_dropped" }
}
```

`.basket` 控件接收外部拖放的文件：`max_capacity` 缺省 `1`（`0` = 禁用）、`filter` 是扩展名列表
（缺省空 = 接受所有文件）、`border_dash` 缺省 `true`；`text` 支持 `{{path}}` 绑定。文件占用、唯一
标识符、三种读写方式、方法（`discard` / `reload` / `clear` / `clone_to_file` / `pick_up` / `read_file` /
`save_file` / `synchronize`）、异常与警告事件详见 [`basket.md`](basket.md)。`AppLayout` 的便捷接口：

```rust
layout.basket(name);                    // Option<&Basket>
layout.basket_mut(name);                // Option<&mut Basket>
layout.basket_files(name);              // Option<Vec<BasketFileInfo>>
layout.basket_picked(name);             // Option<String>
layout.basket_discard(name, id, save)?;
layout.basket_reload(name, id)?;
layout.basket_clear(name, save)?;
layout.basket_clone_to_file(name, id, path)?;
layout.basket_pick_up(name, id)?;
layout.basket_read_file(name, mode)?;
layout.basket_save_file(name, mode, data)?;
layout.basket_synchronize(name, id)?;
```

`LayoutEvent::BasketFilesDropped { name, files }` 在文件被收下时发出；
`LayoutEvent::BasketWarning { name, path, message }` 在文件因被占用等原因忽略时发出。

### 3.13 方格 `tile_grid`

`tile_grid` 是数据驱动的文字方格控件：后端每帧给出每格的文字、逻辑坐标、字体槽与选中态，
控件按 `grid_width × grid_height` 等比缩放到自身区域（扣除 `padding`）并居中。普通符号格
的画布底色 / 悬停强调色描边、控制格的次要底色 / 选中强调色配色都取自主题 `Theme::tile_grid()`；
悬停时背景、文字与边框使用与 `text_button` 相同的 120ms 过渡（由 `Document.animating` 驱动重绘）。

```json
{
  "type": "tile_grid",
  "name": "glyphs",
  "items": "{{glyphs}}",
  "grid_width": 456,
  "grid_height": 403,
  "tile_size": 28,
  "padding": 12,
  "text_size": null
}
```

| 字段 | 缺省 | 说明 |
|---|---|---|
| `name` | 必填 | 控件名，全页唯一 |
| `items` | 必填 | 项数组或 `{{path}}` 绑定到数组；每项字段见下 |
| `grid_width` / `grid_height` | 必填 | 逻辑坐标系尺寸（正数或数字绑定） |
| `tile_size` | 必填 | 每格在逻辑坐标系里的边长（正数或数字绑定） |
| `padding` | 0 | 控件外圈留白（非负数或数字绑定） |
| `text_size` | 自动 | 显式字号（正数或数字绑定）；缺省按格宽自动计算 |
| `hover_background` / `hover_border` / `hover_text` | 主题 | 普通符号格悬停时的填充色、描边色与文字色；支持主题 token 或颜色字符串，未写沿用 `Theme::tile_grid()` |

每个项是对象：

| 字段 | 缺省 | 说明 |
|---|---|---|
| `text` | 必填 | 格子文字 |
| `x` / `y` | 必填 | 逻辑坐标左上角（`grid_width × grid_height` 坐标系） |
| `slot` | `"candidate"` | 字体槽：`"candidate"`（普通符号）或 `"item_number"`（框线等专用字族） |
| `selected` | `false` | 控制格是否选中 |
| `kind` | `"glyph"` | `"glyph"` 普通符号格；`"control"` 控制格（选中用强调色） |

每格注册区域 `"{name}.tile_grid.{index}"`，并产生：

- `LayoutEvent::TileGridClicked { name, index }`：左键点击格子；
- `LayoutEvent::TileGridSecondaryClicked { name, index }`：右键点击格子（先于应用原始 `MouseButton` 事件处理；点在文本编辑框上时仍由编辑框右键菜单优先）；
- `LayoutEvent::TileGridHovered { name, index }`：悬停格变化，`index: None` 表示指针离开全部格子；同一格不重复发事件。

`tile_grid` 不是可聚焦控件（不进 Tab 顺序），`selected` 完全由后端 data 控制；点击只发事件。

### 3.14 加载条 `loading_bar`

`loading_bar` 是静态控件：没有 `name`、命中区域、焦点顺序或事件，外观与进度只由 `style` / `value` 决定。
形状与颜色参考水平滚动条：两条胶囊圆角矩形（背景轨道 + 前景滑块），缺省高 6 点、圆角 3 点，
轨道 `rgba(120,120,130,60)`、滑块 `rgba(160,160,175,160)`，不占用滚动条区域。

```json
{ "type": "loading_bar", "value": "{{progress}}", "width": 200 }
{ "type": "loading_bar", "style": "bounce", "value": "{{progress}}", "width": 200, "height": 8 }
```

| 字段 | 缺省 | 说明 |
|---|---|---|
| `style` | `"progress"` | 滑块外观：`progress` 滑块左侧始终贴齐轨道左侧并随 `value` 变宽（`value == 0` 只画轨道）；`bounce` 滑块固定为轨道宽的 1/4（最短 = 轨道高 × 1.5），`value < 100` 时单程 1 秒从左到右、再从右到左循环，`value == 100` 停成铺满轨道。可写 `{{path}}` 绑定到 `"progress"` / `"bounce"` |
| `value` | `0` | 0–255 的整数，超过 100 自动按 100 处理；可写数字或 `{{path}}` 绑定（绑定值四舍五入并夹到 0–100） |

`width` / `height` 走通用布局字段，缺省 180 × 6 点；`height` 改变时圆角自动取高度的一半。
`bounce` 未完成时窗口壳按 16ms 帧持续重绘；同线程内多根 `bounce` 加载条共享往返相位。
`loading_bar` 属于静态节点，可以放进 `list_box` 行模板。

## 4. 状态归属、生命周期与事件

### 4.1 状态归属

| 状态 | 归属 | 通道 |
|---|---|---|
| 滚动偏移、滚动条拖动、弹出窗、动画 | `AppLayout` | 内部状态，不进 data |
| `list_box` 单选 / 复选、ComboBox 选中 / 文字、CalendarBox 日期、`basket` 文件占用 / 内存缓冲 | `AppLayout` | `LayoutEvent` + getter / setter |
| ActivePanel 位置 / 尺寸 / 收缩 / 可见性 / 滚动、子页面实例 | `AppLayout` | `LayoutEvent` + getter / setter / `subpage` |
| `text_edit` / `text_box` 文本 | 后端 | data 绑定 + `LayoutEvent::TextChanged` |
| radio / check / switch / slide | 后端 | data 绑定 + `LayoutEvent::{CheckBoxChanged, SwitchChanged, RadioButtonChanged, NumericSlideRailChanged}` |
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
            LayoutEvent::ListSelected { name, index } => { /* 单选 */ }
            LayoutEvent::ListSelectionChanged { name, selected } => { /* 复选 */ }
            LayoutEvent::ComboChanged { name, index } => { /* ... */ }
            LayoutEvent::ComboTextChanged { name, text } => { /* ... */ }
            LayoutEvent::CalendarChanged { name, date } => { /* ... */ }
            LayoutEvent::ColorChanged { name, color } => { /* ... */ }
            LayoutEvent::FontChanged { name, selection } => { /* ... */ }
            LayoutEvent::ButtonClicked { name } => { /* ... */ }
            LayoutEvent::TileGridClicked { name, index } => { /* ... */ }
            LayoutEvent::TileGridSecondaryClicked { name, index } => { /* ... */ }
            LayoutEvent::TileGridHovered { name, index } => { /* ... */ }
            LayoutEvent::CheckBoxChanged { name, value } => { /* ... */ }
            LayoutEvent::SwitchChanged { name, value } => { /* ... */ }
            LayoutEvent::RadioButtonChanged { name, group, index, value } => { /* ... */ }
            LayoutEvent::NumericSlideRailChanged { name, value } => { /* ... */ }
            LayoutEvent::ControlActivated { name } => { /* ... */ }
            LayoutEvent::ControlStep { name, delta } => { /* ... */ }
            LayoutEvent::FocusChanged { name, focused } => { /* ... */ }
            LayoutEvent::ActivePanelChanged { name, x, y, width, height, collapsed } => { /* ... */ }
            LayoutEvent::BasketFilesDropped { name, files } => { /* ... */ }
            LayoutEvent::BasketWarning { name, path, message } => { /* ... */ }
        }
    }
}
```

- 普通应用只调 `update`；`sync` / `handle` / `take_events` 保留给需要拆开流程的场景；
- 需要读当前值用 `list_selected(name)` / `list_selected_indices(name)` / `combo_selected(name)` /
  `combo_text(name)` / `calendar_selected(name)` / `calendar_month_mode(name)` /
  `color_box_color(name)` / `font_box_selection(name)`；子页面实例用同名 API 或
  `subpage(name)` / `subpage_mut(name)`；
- 需要从后端改选中项或月份模式用 `set_list_selected` / `set_list_selected_indices` /
  `set_combo_selected` / `set_calendar_selected` / `set_calendar_month_mode`（找不到控件时返回 `false`）；
- ActivePanel 用 `active_panel_rect` / `set_active_panel_rect` /
  `active_panel_collapsed` / `set_active_panel_collapsed` / `active_panel_visible` /
  `set_active_panel_visible`；运行时增删用 `add_active_panel` / `remove_active_panel`；
  拖动 / 缩放结束与展开 / 收缩都会发一次 `ActivePanelChanged`；
- `popup_open()` 可用于 ESC 等全局按键前判断是否有下拉框 / 日历 / 颜色 / 字体面板打开，子页面里的弹窗也计入；`close_popups()` 一次收起全部辅助窗口；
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
- bool / 数字字段（`value` / `expanded` / `enabled` / `auto_wrap` / `visible` / `scrollable_page.height` 等）也支持同样的绑定；
- `image.src` 也按文本绑定解析；写相对路径时静态图片会先按布局文件目录展开，运行时绑定路径相对进程工作目录；
- 值来自 `build` 每帧传入的 `serde_json::Value`；
- 不支持表达式、函数调用或嵌套 `{{}}`。

绑定**默认严格**：

- 文本绑定要求字符串，bool 绑定要求布尔值，数字绑定要求数字，颜色绑定要求能解析为主题 token / `#RRGGBB` / `#AARRGGBB` 的字符串；
  缺失或类型错误都算错误；
- 启动 / 测试可调用：
  ```rust
  layout.validate_data(&data)?;
  ```
  一次返回全部 `BindingError`；
- `build` 在 debug 构建里会做同样校验并断言；release 记录 `tracing::error!` 后继续绘制；
- JSON 里未知字段直接报错，不会静默忽略；
- `list_box` / `scrollable_page` / `combo_box` / `calendar_box` / `basket` / `tile_grid` / `active_panel` / `custom`
  的名字必须唯一。
- 集合绑定：`list_box.items`、`combo_box.items`、`table.header`、`table.rows`、`tile_grid.items`
  都可以写 `{{path}}` 指向 data 里的数组，每帧读取并按严格校验检查元素形状。

demo 的 data 用 `#[derive(Serialize)]` 结构体生成，再由测试调用 `validate_data`，避免手写
`json!` 时字段名和 JSON 绑定对不上。

按状态切换文字、按钮标签时，由 Rust 改变量再传入 data，不需要改 JSON 结构。

## 6. 与完整页面树的关系

本文件描述的是**应用侧布局子集**：容器 / 基础控件 / 列表盒 / 可滚动页面 / 下拉框 /
日期框 / 颜色框 / 字体框 / 表格 / 图片 / `basket` 篮子控件 / `tile_grid` 方格 / `loading_bar` 加载条 / `active_panel` 浮层，足够搭普通设置页、表单和工具面板。完整 v2 页面树（flex / linear / grid /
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
