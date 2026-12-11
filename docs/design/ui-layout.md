# 页面树与布局

本页定义 `cloudui` 窗口内容的页面树、布局算法与 JSON 契约。元素画法、事件与窗口模板见
[`windows.md`](windows.md) / [`self-drawing-panel.md`](self-drawing-panel.md)，容器的两类分工见
[`container.md`](container.md)；页面树与布局引擎放在 `cloudui::layout`，窗口壳放在
`cloudui::window`，`cloudui::render` 只负责把最终几何画成位图。

> 应用宿主当前可用的 JSON 界面子集（页面 / 分组 / 面板 / 常用控件 / 尺寸与响应式 / grid /
> 简单数据绑定）见 [`app-layout.md`](app-layout.md)；本页是完整的 v2 页面树契约，子页面
> `repeat`、列表盒虚拟化等尚未接进应用加载器的部分仍以 `app-layout.md` 为准。

## 1. 目标与边界

- 一个窗口只有一棵主 Page 树；多页面 / Tab 用子页面嵌套与显隐表达。
- 窗口内容是一棵树，不是平铺元素表：节点负责结构、布局、尺寸与数据，渲染器只拿布局后的绝对几何。
- 布局是 `Page` / `Stem` / `ControlsContainer` / `SubpageContainer` 的属性，不是独立节点。
- JSON 是初始内容；运行时仍需支持按节点更新、增删和重新布局。
- 不引入第二套控件字段：布局文件里的控件字段与 `set_content` 元素表保持一致。

## 2. 节点模型

```text
Page（主页面，一窗口一棵）
└─ layout = flex(row)（缺省）
   ├─ Stem（无外观，只分组 / 布局）
   │  └─ layout = linear（强制 row）
   │     ├─ Control
   │     └─ ControlsContainer（panel）
   │        └─ layout = grid
   │           ├─ Control
   │           └─ SubpageContainer
   │              └─ Subpage（可重复实例）
   └─ SubpageContainer
      └─ Subpage（可重复实例）
```

| 节点 | 职责 | 是否有外观 | 是否有 layout |
|---|---|---|---|
| `Page` | 主页面根，拥有窗口内容区 | 可有根背景 | 有，缺省 `flex` |
| `Stem` | 抽象分组，只负责结构和布局 | 没有，不绘制、不参与视觉样式 | 有，缺省 `flex` |
| `ControlsContainer` | 控件容器，例如 `panel` | 有背景 / 边框 / 圆角 / padding | 有，缺省 `flex` |
| `SubpageContainer` | 子页面容器（后续实现），只放 `subpage` | 无自己的视觉外观 | 有，缺省 `flex` |
| `Control` | 叶子控件，例如 `label` / `button` / `text_edit` | 有 | 没有 |
| `Subpage` | 引用另一份 Page 布局，可重复实例化 | 由子页面根决定 | 子页面内部有；父级只看到一个外框 |

- 容器的两种分工、允许的子节点和视觉规则见 [`container.md`](container.md)。
- `self_drawing_panel` **不是容器**，是带内部 draw list 的特殊控件；它出现在 `Control` 这一类，
  其 `children` 属于控件内部组合内容，不套用容器子节点矩阵。
- `Stem` 可以被命名（供宿主寻址），但没有 `fill` / `border` / `radius` 等视觉字段。
- 容器的 `children` 直接挂在它下面，不需要再套一层 `layout` 节点。
- `subpage` 必须放在 `SubpageContainer` 下；旧布局直接挂在 Page / Stem / ControlsContainer
  下的写法只保留迁移期兼容。
- 一个网格单元格建议只放一个节点；需要多个节点时用 `Stem` 或控件容器包起来。
- 页面树节点的绘制顺序与命中顺序按树顺序；绝对定位节点仍在树里，按树顺序参与叠放。
- 节点名称在同一个作用域内唯一；子页面实例有独立作用域，完整路径由实例路径拼接。

## 3. 布局

所有布局共用一组基础属性：

```json
{
  "layout": {
    "type": "flex",
    "direction": "row",
    "gap": 8
  },
  "padding": 12
}
```

- `layout.type` 缺省 `flex`；`direction` 缺省 `row`。
- `padding` 属于宿主 content box；`gap` 只作用于相邻子节点，不加在最外侧。
- `margin` 只允许在 `flex` 和绝对定位子节点上使用；`linear`、`grid` 不支持子节点 margin。
- 不做 margin collapse；flex 子节点的 margin 与 `gap` 直接相加。
- 子节点尺寸、绝对定位、溢出规则见第 4 节。

### 3.1 线性布局 `linear`

- 强制 `direction = row`，没有 column 写法；纵向排列用 `flex` 的 `direction = column`。
- 单方向、不换行、不拉伸、不做交叉轴对齐。
- 只支持统一 `gap`，不支持子节点单独 `margin` / `align_self`。
- 从宿主 content box 的左上角开始排列。
- 子节点保持自己的尺寸约束；超出宿主时按宿主的 overflow 规则处理。

### 3.2 弹性布局 `flex`（缺省）

- `direction`: `row` / `column`，缺省 `row`。
- `wrap`: `nowrap` / `wrap`，缺省 `nowrap`。
- `justify`: `start` / `center` / `end` / `space-between` / `space-around` / `space-evenly`。
- `align`: `start` / `center` / `end` / `stretch`。
- `gap`、子节点 `margin`、`grow` / `shrink` / `basis`、`align_self`。
- `grow` 子项如果量出来就占满整行（自动宽度的文本编辑框这类“填满”控件），基准尺寸按 0 算，
  剩余空间由 `grow` 分配；否则它会把整行吃光、自己被挤出容器。
- 交叉轴默认 `stretch` 还是不拉伸，由第 4 节的尺寸规则决定；实现时必须固定一个缺省。

### 3.3 网格布局 `grid`

- 仍是“轨道 + 单元格”模型，不改用流式。
- 列 / 行支持固定值、百分比、`fr`、`auto`（`minmax` 暂未实现）。
- 子节点可指定 `row` / `column` / `row_span` / `column_span`；未指定时按行优先自动流，自动流会跳过已占用的格子。
- `gap` 同时给行、列间距；`row_gap` / `column_gap` 可单独覆盖。
- **自动列**：`columns` 留空、只给 `min_item_width` 时，按容器宽度算列数（`floor((宽度 + 列距) / (最小列宽 + 列距))`，至少 1 列），每列 `1fr` 等宽；窗口变窄自动减列。`columns` 与 `min_item_width` 不能同时给。
- 标了 `truncate` 的文字（带标签控件里的标签）在横向 flex 行里按剩余宽度收缩，超出部分画「…」；固定尺寸控件不受影响。
- 跨行 / 跨列内容超出覆盖的轨道总和时，差额平摊到这些轨道。
- 支持宿主 `padding`；不允许子节点 margin。
- 一个单元格建议只放一个节点；多个节点用 `Stem` / 控件容器包成一组。

### 3.4 响应式布局 `responsive`

采用可换行的流式方案：

- 单方向排列，空间不够自动换行。
- 缺省 `direction = row`；方向、换行和断点规则在实现时固定。
- 子节点支持固定宽度、百分比宽度、`auto`、`min_width` / `max_width`。
- 行高由该行最高子节点决定。
- 可配置断点；断点只改变布局参数（方向、列数 / 子项宽度），不改变页面树结构。
- 不自动缩放字体；字号仍由主题 / 控件属性决定。
- `gap` 和宿主 `padding` 可用；子节点 margin 是否开放待实现细化，默认不建议开放。

### 3.5 绝对定位

绝对定位是技术性定位模式，不是第五种页面布局：

```json
{
  "type": "button",
  "name": "close",
  "position": "absolute",
  "inset": { "top": 8, "right": 8 },
  "w": 24,
  "h": 24
}
```

- 绝对定位节点脱离正常布局流，不参与父布局的尺寸分配。
- 支持 `left` / `top` / `right` / `bottom` / `inset`，相对父节点 padding box。
- `position` 不是 `absolute` 时，`x` / `y` 在 v2 中不允许作为普通布局坐标使用。
- 绝对定位节点按树顺序叠放；后续如需显式层级再加 `z_index`。
- 用于关闭按钮、角标、遮罩、浮层等场景。
- `AppLayout` 的 `active_panel` 对应用根级覆盖层：覆盖层本身绝对定位铺满窗口，
  面板坐标相对窗口内容区而不是页面根 padding；覆盖层在普通页面内容之后绘制，
  因此面板与胶囊始终盖住下层控件（见 [`app-layout.md`](app-layout.md)）。

## 4. 尺寸与测量

### 4.1 盒子模型

- `box-sizing: border-box`：`w` / `h` 包含 padding 与 border。
- `padding` 只属于宿主；子节点用 `margin`（仅 flex / absolute）或父布局的 `gap`。
- `linear` / `grid` 不支持子节点 margin。

### 4.2 尺寸来源

节点的 `w` / `h` 支持：

- 固定值；
- 百分比：相对父节点 content box；
- `auto`：由内容 / 子节点测量；
- flex 的 `grow` / `shrink` / `basis`；
- grid 轨道的 `fr`（`minmax` 暂未实现）；
- `min_width` / `max_width` / `min_height` / `max_height`；
- `aspect_ratio`。

百分比只在父轴尺寸确定时生效；父轴是 `auto` 时按 `auto` 处理并记日志，避免循环依赖。

### 4.3 两阶段

1. **measure**：自底向上量节点固有尺寸；文字 / 图片 / 子页面都参与。
2. **arrange**：自顶向下分配最终位置和尺寸。

需要换行的布局（`responsive` / `flex wrap`）允许在 arrange 阶段再次测量行高。

### 4.4 根页面与窗口

- `page.w` / `page.h` 可省：
  - 创建窗口时使用创建参数；
  - 加载布局时使用窗口当前尺寸；
  - 文件里写了就覆盖。
- 根页面可以固定尺寸，也可以一个轴 `auto` 由内容撑开；窗口最小 / 最大尺寸由顶层约束限制。
- 窗口内容尺寸变化时重新 measure / arrange；不自动改字号。
- 子页面根节点的外框由 `SubpageContainer` 的布局分配；内部再按子页面自己的 root layout 排。

### 4.5 溢出与裁剪

- 每个宿主需要明确 `overflow`：默认裁切还是允许溢出，实现时统一。
- 纵向滚动容器（`scroll_vertical`）布局子内容时把纵向约束放宽为无限，内容高度由子节点决定；横向仍按视口宽度夹紧。
- 需要滚动的容器使用独立滚动属性，不复用文本控件内部的滚动条。
- 绝对定位节点不改变父级的 overflow 判断，但仍受父级裁切影响。

## 5. v2 JSON 契约

### 5.1 顶层

```json
{
  "version": 2,
  "page": {
    "w": 500,
    "h": 360,
    "layout": { "type": "flex", "direction": "row", "gap": 8 },
    "padding": 12,
    "children": []
  },
  "data": {}
}
```

- `version: 2` 表示页面树格式。
- `page` 是主 Page；一个窗口一份。
- `data` 是子页面 `repeat` / `{{...}}` 的数据上下文，可由宿主创建时或运行时提供。
- 顶层直接写控件数组、或写 `controls` / `elements`，属于旧格式兼容语法，见第 7 节。

### 5.2 节点字段

| 字段 | 说明 |
|---|---|
| `type` | `stem` / `subpage` / `subpage_container` / `list_box` / 控件类型（`panel`、`label` 等） |
| `name` | 控件 / 分组 / 容器名；同一作用域唯一 |
| `layout` | 仅 Page / Stem / ControlsContainer / SubpageContainer；布局对象 |
| `padding` | 宿主内容区内边距 |
| `position` | `absolute` 时脱离布局流 |
| `w` / `h` | 尺寸；沿用旧格式字段名 |
| `children` | Stem / ControlsContainer / SubpageContainer 的子节点 |
| `visible` | `false` 时不占位（类似 `display: none`） |
| `events` / `regions` | 沿用现有控件 / 区域语义 |

子页面节点：

```json
{
  "type": "subpage",
  "name": "rows",
  "src": "list-row.json",
  "repeat": "items",
  "key": "id",
  "max_instances": 100
}
```

- `subpage` 必须放在 `SubpageContainer.children` 里；容器负责外框、排列和裁剪。
- `list_box` 是具体的子页面容器：它的模板声明在 `list_box.subpage` 数组里，只使用第一个元素；
  详细契约见 [`list-box.md`](list-box.md)。
- `src` 相对当前布局文件解析，再按布局路径搜索链查找。
- `repeat` 指向数据上下文中的数组；省略时只创建一个实例。
- `key` 是稳定标识；省略时用下标，但列表增删建议必须写。
- 子页面文件也按自己的 `version` 解析；未知版本整份布局失败。

### 5.3 必填与可空

- **必填字段缺失**：整份布局失效；记 `error` 日志，窗口保持原样。
- **可空字段缺失**：按缺省值 / 空串处理；记 `warn` 日志（同一字段每次加载只记一次，避免刷屏）。
- 必填示例：节点 `type`、控件 `name`、子页面 `src`、`layout.type`（写了 `layout` 时）。
- 容器子节点必须符合 [`container.md`](container.md) 的矩阵：`subpage_container` 只能放 `subpage`；
  新布局不允许把 `subpage` 直接挂在 Page / Stem / ControlsContainer 下。
- `subpage.required` 是数据项必填字段数组（相对 `item`）；任一项缺失整份布局失败。
- 可空示例：`padding`、`gap`、`visible`、`repeat`、`key`、`w` / `h`。
- 子页面缺字段同样遵守：必填失败整份布局失效，可空按缺省并记日志。

## 6. 子页面实例化

子页面是**模板 + 可重复实例 + 数据上下文**，不是简单 include。

### 6.1 数据上下文

- 窗口有一份页面数据，例如 `data.items`。
- `repeat` 指向其中的数组；每个 item 创建实例。
- 实例内可用：
  - `item`：当前数组项；
  - `index`：从 0 开始的下标；
  - `key`：稳定标识；
  - `params`：实例级参数（后续可加）。
- 数据更新通过 `set_data(table)` 写回，按 key 做增删改，模板只解析一次。
- 创建 / 加载布局时也可以带数据；后续 `set_data` 只重跑最近一次布局，不重新读文件。

### 6.2 声明式绑定 `{{...}}`

只允许用在展示字段：

```json
{ "type": "label", "name": "title", "text": "{{item.title}}" }
{ "type": "image", "name": "icon", "img": { "path": "{{item.icon}}" } }
```

- 支持简单的属性路径，不支持函数调用、算术、条件表达式；状态选择用 6.2.1 的状态值表。
- 不允许用 `{{...}}` 改 `type`、`layout`、`children`、`position` 等结构字段。
- 不支持嵌套 `{{}}`。
- 必填绑定值缺失：整份布局失效并记 `error`；可选字段缺失按空串并记 `warn`。
- 路径字段（图片 / SVG）仍受现有路径搜索和安全限制。

### 6.2.1 状态值 `state`

展示字段的值可以写成状态表，由当前实例状态选择：

```json
"color": {
  "state": {
    "0": "#FF222222",
    "1": "#FFFF0000",
    "2": "#FF0000FF",
    "default": "#FF222222"
  }
}
```

- 键是状态值（`0` / `1` / `2`），`default` 是找不到对应键时的兜底；两者都没有时为空。
- `list_box` 行模板提供 `item_state`、`selected` / `focused`、`hovered`；其他实例缺省按 `0`。
- 状态表只用于展示字段；展开后各状态共用同一份测量结果，不能靠它改变行高、行宽或结构。
- 状态表可以嵌在数组 / 对象里，例如 `runs[].color` 或 `img` 的展示属性。

### 6.3 实例路径与事件

- 实例路径形如 `rows[0]`、`rows[1]`；如果子页面在命名容器里，完整路径带上容器名，
  例如 `pages.rows[0].title`。
- 路径 API 同时接受实例下标与实例 key：`rows[1].title`、`rows[abc].title`、`rows["abc"].title`
  指向同一个节点；数字 key 与下标无法区分，只保留下标写法。
- 控件名在实例内局部唯一，跨实例允许重名。
- 运行时保留页面树与节点路径索引（`PageLayout`），改可见性 / 数据后重新测量、展开，不重读文件。
- 事件载荷：
  - `subpage`：子页面名；
  - `instance`：实例路径；
  - `item_index`；
  - `item_key`；
  - `control`：局部控件名；
  - `control_path`：完整路径。
- 控件内部仍用实例前缀名（例如 `rows_0_title`）保证布局内唯一，但 `event.control` 给局部名
  （例如 `title`），完整路径用 `event.control_path`。
- 一个窗口只跑自己那套事件处理；子页面不单独跑事件循环，事件冒泡到窗口。
- 已提供按路径寻址的 `set_visible(path, visible)`、`get_text_at` / `set_text_at` /
  `update_content_at`；旧的按控件名 API 保留给非页面树控件。
- 节点级 `insert` / `remove` 和列表 keyed diff 尚未接入；当前用 `set_data` 整份重建实例。

### 6.4 文字测量

- `auto` 文本通过宿主装入的 `LayoutMeasureHook` 量：`text` / 字号 / 行距 / 字体槽 → `(宽, 高)`。
- 量尺与渲染器共用同一套字库和整形管线（`SharedMeasurer`），不是按字符数估算；
  量尺不可用时才退回旧的字符宽度估算。
- 多行高度 = 行高 × 行数 + 行距 × (行数 − 1)。
- 测量单位是点；窗口渲染仍按 DPI / 缩放整体换算。

### 6.5 虚拟化

```json
{
  "type": "subpage", "name": "rows", "src": "row.json",
  "repeat": "items", "key": "id",
  "virtualize": {
    "axis": "y",
    "viewport": 300,
    "item_height": "auto",
    "overscan": 1
  }
}
```

- `axis`：`y`（默认，纵向）/ `x`（横向）。
- `viewport`：可见区高度 / 宽度（点）；省略时用模板 `page` 的固定 `h` / `w`。
- `item_height`：数字 = 固定步长；省略或 `"auto"` = 用 `LayoutMeasureHook` 逐项量实际高度（变高行）。
- `overscan`：可见区外额外创建几项，缺省 1。
- 只把可见窗口的实例挂到页面上；前面的项用一个固定高度的 spacer 占位，窗口边界由窗口自身裁剪。
- 滚动由宿主 API 驱动；`set_data` 保留当前偏移。
- 虚拟化时忽略 `max_instances`。
- keyed identity：有字符串 `key` 的实例内部控件名前缀用 key（如 `rows_a_title`），重排后名字不变；
  更新内容时按控件名复用同名自绘编辑状态，焦点 / 选区 / 输入中的文本不重建。
- `set_data` 数据完全相同时直接跳过；变化时重建当前可见窗口。自动触底加载仍需宿主在滚动事件里判断后
  `set_data`。
- `list_box` 复用同一套窗口化：滚动只替换可见行，不重建整份内容；固定行高直接算偏移，
  `item_height = "auto"` 用逐行高度缓存，未测量行先按估算值定位。

### 6.6 生命周期与限制

- 子页面模板按文件路径缓存；文件变化不自动监听，加载布局时整份重载。
- 循环引用、总实例数、总节点数、最大深度都要有限制；沿用并扩展现有 4 MB / 512 元素 / 深度 8 的预算。
- 子页面不可见（`visible: false`）时不占位，父布局按不存在处理。
- 未开 `virtualize` 时列表项仍受 `max_instances` 限制；开了虚拟化后只挂可见窗口，但 `set_data`
  仍整份重建可见实例，keyed diff 与自动触底加载待接入。

## 7. 旧格式兼容

- 没有 `version` 或 `version: 1`：按旧绝对坐标格式解析，行为不变。
- 顶层 `controls` / `elements` / 控件数组、`panel.children`、`x` / `y` / `w` / `h` 均保持原语义。
- 旧格式内部适配成 `Page(layout = absolute)`，让上层统一走页面树。
- `version: 2`：
  - 普通节点不能用 `x` / `y` 做布局坐标；
  - 绝对定位必须显式 `position: "absolute"`；
  - 未声明 `version` 的文件不会因为出现 `layout` 字段自动升级，避免误判；
   - 旧文件里直接挂在 Page / Stem / ControlsContainer 下的 `subpage` 在迁移期继续解析并记 `warn`，
     新格式按 [`container.md`](container.md) 使用 `subpage_container`。
- 未知 `version`、v2 必填字段缺失、布局类型未知：整份布局失效并记 `error`。
- 旧文件不需要迁移；后续可提供迁移工具，把旧格式转成 v2 的绝对定位页面树。

## 8. 引擎边界

- 页面树、布局算法、子页面实例化放在 `cloudui::layout`。
- `cloudui::window` 只负责窗口壳、分层贴图、命中测试和文本宿主。
- `cloudui::render` 只接收布局后的几何和 `Document`，不实现 flex / grid。
- 布局可以在工人线程完成后生成新的 `Document`，UI 线程只负责贴图、命中测试和文本宿主。
- 绝对定位、子页面、数据变化都必须按树顺序更新绘制顺序和命中顺序。

## 9. 待实现时固定

以下不是设计分歧，但实现前必须落成常数 / 规则：

- `flex` 交叉轴缺省是否 `stretch`。
- `responsive` 的断点字段与换行后的列数规则。
- `grid` 轨道语法的具体字符串 / 对象写法。
- `overflow` 的缺省值。
- 子页面路径搜索顺序与旧格式的兼容细节。
- 布局失败时的日志字段与错误码。

## 附录 A：旧绝对坐标格式（仍生效）

- 顶层是对象（也可以直接是控件数组）；`controls` 与 `elements` 等价，根数组等价于只有控件、
  尺寸用窗口缺省。
- 每个控件都必须写 `name`：英文字母开头，后续只允许英文字母 / 数字 / 下划线，最长 255；
  同一份布局里区分大小写唯一；不能是 Rust 关键字。
- `width` / `height` 可省：加载布局时用窗口当前尺寸，创建窗口时用创建参数；文件里写了就覆盖。
- `regions` 与 `set_content` 的 `regions` 同义；`drag` 缺省 `true`。
- 路径字段（`svg_path` / `img.path`）先按布局文件所在目录找，再逐级向上找。
- 文件上限 4 MB；控件数量、文字长度、图片像素等沿用通用内容限额。
- 动态控件和区域条目可以带 `events`；键是窗口动作名，值由宿主分发。未知动作让整份布局失败。
- 静态元素（`rect` / `label` 等）不能直接写 `events`；要接事件请加 `regions`。
- 加载布局只排队一个请求；失败时本次调用报错，窗口保持原样。
- 布局文件不监听变化；改文件后重新调用或重启宿主。
- 辅助窗口同样支持加载布局。
- 布局文件中的窗口级选项（`interactive` / `shadow` / `background`）在创建窗口时给。
- 旧格式不做 `include` / 变量替换 / 自动布局约束。
