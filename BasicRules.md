# BasicRules.md

本文件是 Cloud UI 的基本规则：仓库级约定与不能违反的架构方向。

## 前后端分离

- 应用界面设计**尽可能写在 JSON 文件里**（`AppLayout`）：窗口标题 / 尺寸、页面树、容器、控件、静态文字与 `{{...}}` 数据绑定都属于前端。
- Rust 文件只保留**后端交互逻辑**：`Application` 状态、`Application::update` 里的事件处理、主题切换、对话框、数据来源；`Application::view` 只准备这一帧的数据并调用 `AppLayout::build`。
- 能写成 JSON 的应用页面不要为了省事退回 Rust 手搭 `View`。JSON 加载器缺的节点类型应扩展 `AppLayout`，而不是在 Rust 里长期复制一份界面。
- 例外：库内部控件测试、渲染 / 画布级原型、动态内容暂时无法用 JSON 表达的部分可以直接使用 `View`；例外应尽量局限在测试或临时原型里。
- 布局格式、加载 API、数据绑定和当前支持的节点见 [docs/design/app-layout.md](docs/design/app-layout.md)。

## 状态与绑定

- 复合控件（`list_box` / `scrollable_page` / ComboBox / CalendarBox）的滚动、选中、弹窗状态由 `AppLayout` 自管理，通过 `LayoutEvent` 通知后端；
- 低层输入值（文本、radio、check、switch、slide、原始 `drop_down_button`）由后端 data 控制；
- 应用每帧调用一次 `AppLayout::update(ctx)`，不要自己拆 `sync` / `handle` / `take_events`；
- 应用后端按控件拆分事件响应，顶层只做路由；
- 绑定默认严格：缺失字段、类型错误、未知字段、状态控件重名都应直接报错，不静默兜底。

## 控件边界

- **图标按钮 / 图标和文字按钮完全分离**：不做“既有 SVG 图标又有文本”的按钮；图标按钮只放图标，文字按钮只放文字。
- 文本按钮不能使用 SVG 图标，但可以使用 emoji（走普通文本 shaping，允许彩色 emoji）。
- `list_box` / `text_list` 一律不接键盘切换 / 移动选中项；键盘只用于 Tab 进出和普通焦点路由。
- `table` 没有选中行 / 悬停行的渲染效果；需要选中或悬停反馈时，在单元格里放复选框 / 按钮，或由应用自己画状态。
- `check_box` / `radio_button` / `switch` 只画控件本体；需要可点击文字时用
  `check_box_with_label` / `radio_button_with_label` / `switch_with_label`，标签本身仍是静态文字。
- `text_edit` / `text_box` 的可接触性统一用 `accessibility`：`full` / `read_only` / `disabled`；
  不再保留独立的 `read_only` / `enabled` 字段。
- 按钮、图标按钮、按钮滑轨、数值滑轨都有 `enabled`（缺省 true）；禁用时转灰、不进焦点顺序、不响应鼠标。
- 动态表格需要逐行数据 + 行内控件时用 `table.row_template` + `rows: "{{path}}"`；
  `table.rows` 普通二维单元格模式继续保留。

## 窗口

- 独立窗口和辅助窗口的圆角半径统一为 **8pt**（`WindowOptions::corner_radius` 缺省值 / 辅助窗口主题）。
- **置顶与模态辅助窗口**：独立窗口被设为置顶时，显示它的模态辅助窗口资产期间暂时取消独立窗口置顶、改由该模态辅助窗口资产置顶，模态辅助窗口销毁后重新置顶独立窗口；独立窗口未被设为置顶时，显示它的模态辅助窗口资产只让该资产置顶，独立窗口本身保持不变。
- **辅助窗口拖拽**：辅助窗口的 `allow_mouse_drag` 属性（缺省 `false`）决定它能否被鼠标拖拽移动；模态辅助窗口拖拽时所有者独立窗口按相同位移同步移动，非模态辅助窗口拖拽时只移动自身、所有者独立窗口保留原位置。内置对话框模板（消息 / 文本输入 / 文本列表）的 `allow_mouse_drag` 始终为 `true`；下拉式文本列表框（`combo_box`）、日历框（`calendar_box`）、快速字体选择框（`quickfontbox`）、快速颜色选择框（`quickcolorbox`）、提示框（`hint_box`）的辅助窗口部分 `allow_mouse_drag` 始终为 `false`。
- `AppLayout` / `View::title_bar` 的最小化、最大化 / 还原、关闭按钮由窗口壳自动执行
  `ctx.minimize()` / `toggle_maximize()` / `close()`；应用不再需要写对应 `RegionClicked` 分支，
  独立窗口和辅助窗口都适用。

## 字体

- **推荐使用更纱黑体**：Cloud UI 的界面、控件、示例与预览统一推荐 **更纱黑体 UI SC**（`Sarasa UI SC`），
  也是默认界面字体；系统没有这个字体时统一兜底 **微软雅黑**，两者都没有才退回平台界面字体清单。
- 该规则对所有控件（含 `list_box` / `scrollable_page` / ComboBox / CalendarBox / QuickFontBox /
  QuickColorBox 等复合控件及其辅助窗口）生效。
- 控件样式可以改字号、颜色、字重，但不要为单个控件各写一套默认字族；应用显式配置界面字体时以配置为准。

## 滚动条

- **根页面不支持滚轮滚动，也不绘制滚动条**；根页面内容需要滚动时，必须在根页面里放一个显式
  `scrollable_page` 容器，由它承担滚动和滚动条。
- 所有滚动条统一以 `scrollable_page` 为基准：厚度 **6pt**、轨道四边内缩 **2pt**、圆角为厚度一半；
  轨道 `rgba(120,120,130,60)`，滑块 `rgba(160,160,175,160)`；水平滚动条使用同样规格。
- 滚动条轨道最大长度必须避开圆角：
  - 垂直：**控件内部高度 - 4 - 控件圆角半径 × 2**；
  - 水平：**控件内部宽度 - 4 - 控件圆角半径 × 2**；
  - 同一控件同时出现垂直 / 水平滚动条时，再互相让出对方厚度 + 内缩。
- 所有滚动条的滑块最短长度 = **滚动条厚度 × 1.5**：水平滚动条取高度，垂直滚动条取宽度；
  按内容比例算出的长度更短时按这个下限画，且不超过整条轨道。
- 适用于所有带滚动条的控件：`list_box` / `text_list` / ComboBox 列表 / `scrollable_page` /
  多行 `text_box` 以及独立 `ScrollBar` 元素；新控件不要各自写一份尺寸、颜色或下限。
- 统一常量由 `cloud-ui-render` 提供：`SCROLLBAR_THICKNESS` / `SCROLLBAR_INSET` /
  `SCROLLBAR_TRACK_COLOR` / `SCROLLBAR_THUMB_COLOR` / `SCROLLBAR_MIN_THUMB_RATIO`。

## 控件圆角

- 以下控件外框统一使用 **6pt** 圆角：单行 / 多行编辑框、文本按钮、SVG 扁平按钮、`list_box`、
  `text_list`、`scrollable_page`、`panel`、`drop_down_button`。
- 统一常量由 `cloud-ui-render` 的 `CONTROL_RADIUS` 提供；新控件默认使用它，不要各写一套。
- 列表盒 / 文本列表的行背景圆角统一为 **4pt**（`ROW_RADIUS`）；选中、悬停都保持圆角矩形。
- 复选框等更小的内部圆角可以单独定义。

## 开关

- 开关轨道宽度固定为 **高度 × 2 + 2 物理像素**，不再单独配置 `width`；改高度时宽度自动跟随。

## 页面与文件

- 一个页面的布局写在一个 JSON 文件里，不按控件 / 区域拆成多份；当前 `AppLayout` 的一个 JSON 对应一个窗口的根页面。
- 多窗口各自加载自己的布局文件，不把多个窗口塞进同一份 JSON。
- 建议对应这个页面布局的后端逻辑 Rust 文件与布局文件**同名（不含后缀）**：
  `cloud-ui.json` ↔ `cloud-ui.rs`；目录可以不同，但文件主名保持一致，方便按页面成对查找和修改。
- **强制**：`scrollable_page` / `list_box` 这类页面容器不允许写 `children`；页面内容必须放在独立的
  子页面 JSON 里，用 `subpage` 字段绑定。子页面路径相对当前布局文件；`include_str!` 内嵌的 demo
  用 `AppLayout::parse_with_sources` 提供路径到文本的映射。同一节点同时写 `children` 和 `subpage`
  直接报错。

## 窗口内浮层（ActivePanel）

- `active_panel` 是主窗口内的浮层子页面容器，**不是独立窗口**：必须直接挂在页面根节点下，
  坐标相对窗口内容区，构建时放进普通页面内容之后的全窗口覆盖层。
- 展开面板与收缩胶囊**始终在当前窗口最顶层**，遮挡下层普通控件；指针按下某个面板时它移到最上层。
- 子页面是独立的 `AppLayout` 实例，`src` 相对布局文件；控件名、radio group、列表 action、
  `custom` 名统一加 `"{name}/"` 前缀，`data` 与外层共享。
- 标题栏拖动移动，四边 / 四角缩放并显示对应的缩放光标，拖动时吸附窗口边缘与其他面板边缘；
  拖到左右 / 顶部边缘释放会停靠成半屏 / 铺满内容区；
  点右上角减号收缩成 64 × 28、圆角 12 的胶囊，点胶囊右侧加号恢复原宽高；
  展开面板与胶囊用同一套圆角边框，位置与尺寸夹在窗口内容区内。
- 子页面内容超出面板时在面板内滚动，不撑开面板；`title` 支持 `{{...}}` 绑定。
- 面板标题栏只有收缩减号，没有关闭按钮；应用可用 `set_active_panel_visible` 隐藏 / 恢复，
  或用 `add_active_panel` / `remove_active_panel` 动态增删。
- 停靠 / 展开 / 收缩有 160ms 的视觉过渡；展开时先长外框，动画结束后再构建内容并淡入；
  拖动与拖角缩放跟手，不做延迟动画。
- 面板顺序、位置、尺寸、收缩与可见性可用 `panel_snapshot` / `apply_panel_snapshot` 导出 / 恢复，
  落盘位置由应用决定；指针按下改变层级时发 `ActivePanelLayerChanged`。
- 子页面里可以再放 `active_panel`：嵌套面板画在父面板内容区内，随父内容裁剪 / 滚动，
  坐标与事件都按父面板内容区计算，不会提升到窗口顶层。
- 文本编辑是独立子窗口，画在文档位图之上；被面板盖住的文本宿主整块隐藏（下层面板被上层盖住时
  同样处理），避免编辑框漏在浮层最上面。
- 面板高度**不按内容自动撑开**：内容超出时在面板内滚动，这是有意的固定尺寸设计，不是待办。

## 复合控件与辅助窗口

- `ComboBox` / `CalendarBox` 这类复合控件由一个主控件和一个辅助窗口组成；辅助窗口的布局、尺寸、位置、阴影留白、焦点与收起逻辑都是控件的**内置布局**。
- `CalendarBox` / `QuickFontBox` / `QuickColorBox` 的辅助窗口支持按“**资产窃取**”语义转移：
  同一窗口里点击另一个同类 `DropDownButton` 时，旧辅助窗口退休，新按钮重新绑定并展开一份
  **内容重置为新按钮当前值**的辅助窗口；同一窗口里同类辅助窗口最多只保留一个。
- 页面 JSON 只声明控件本身（如 `name` / `items` / `selected` / `width`），不描述辅助窗口内部布局；不需要、也不允许为弹窗再写一份 JSON 或 Rust `View`。
- 辅助窗口的外观通过主题和控件样式字段调整；需要新增可配置项时扩展控件样式 / 节点字段，不引入第二份页面布局。
- 应用只需要调用 `AppLayout` 的 `sync` / `handle` / `take_events`，不自己创建、摆放或管理辅助窗口。
