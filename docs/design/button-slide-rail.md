# 按钮滑轨 `button_slide_rail`

用于一组互斥的文字选项，例如设置程序顶部的页面导航。外观是「胶囊轨道 + 选中滑块」，
交互是**单击切换**，不是拖动。

只支持横向排列。

## 1. 结构

从后到前：

1. 外层圆角矩形边框：`border_color` + `border_width`；
2. 内部圆角填充：`back_color`；
3. 选中项圆角滑块：`slider_color`，按项目矩形内缩 `thumb_inset`；
4. 每个文本项目：`list[i]`，居中绘制。

滑块先画、文字后画，保证选中文字始终可见。

## 2. 样式字段

`ButtonSlideRailStyle`：

| 字段 | 说明 |
|---|---|
| `list: Vec<String>` | 文本项目；顺序就是点击下标 |
| `selected: usize` | 当前选中项；越界夹到最后一项 |
| `width` | 控件总宽；JSON 里通常写 `"100%"` |
| `height` | 控件总高 |
| `padding` | 轨道内边距 |
| `gap` | 项目间距 |
| `radius` | 外框圆角 |
| `border_color` / `border_width` | 外框颜色 / 线宽 |
| `back_color` | 内部填充色 |
| `slider_color` / `thumb_inset` | 选中滑块颜色 / 相对项目矩形的内缩 |
| `text_size` | 文字字号 |
| `normal_item_color` / `selected_item_color` | 未选中 / 选中文字色 |
| `enabled` | 是否可点击 / 滚轮切换；缺省 true，禁用时自动转灰并追加 `disabled` |

项目宽度 = `(控件宽度 - padding × 2 - gap × (n-1)) / n`。

`Theme::button_slide_rail()` 提供颜色 / 字号 / 圆角默认值。默认 `slider_color` 与
`border_color` 相同；`ButtonSlideRailStyle::default()` 和 `Theme::button_slide_rail()` 都遵守这一点。

## 3. JSON 节点

```json
{
  "type": "button_slide_rail",
  "name": "settings-nav",
  "list": ["输入", "候选", "词库", "短语", "翻译", "主题", "脚本", "调试"],
  "selected": 0,
  "width": "100%",
  "height": 44,
  "text_size": 12,
  "border_color": "#3a3a46",
  "back_color": "#28282f",
  "slider_color": "#3a3a46",
  "selected_item_color": "#ececf2",
  "normal_item_color": "#9696a2"
}
```

- `name` 必填；
- `list` 必填，非空字符串数组；
- `selected` 可选，缺省 0；
- `width` / `height` 使用通用尺寸字段，通常宽度写 `"100%"`；
- `text_size` 可选，覆盖项目文字字号，必须大于 0；缺省取主题；
- 颜色字段都可选，缺省用主题值；值支持 `#RRGGBB` 与 `#AARRGGBB`；
- `slider_color` 缺省跟随 `border_color`（包括 JSON 里刚设置的边框色）。

## 4. 只读属性

`selected_index` / `selected_item` 由 `AppLayout` 内部状态提供，只读：

```rust
let index: Option<u16> = layout.button_slide_rail_selected_index("settings-nav");
let item: Option<String> = layout.button_slide_rail_selected_item("settings-nav");
```

- `selected_index`：第一个项目为 0，第二个为 1，依此类推；`u16`；
- `selected_item`：当前选中项的文本；
- 控件不存在时返回 `None`；
- 不提供 setter；要改变选中项由用户点击或重建控件时写 `selected` 初始值。

## 5. 交互与事件

- 每个项目登记一个区域：`{name}.button_slide_rail.{index}`；
- 区域 handler：`button_slide_rail_index = "{name}\u{1f}{index}"`；
- `AppLayout` 收到 `RegionClicked` 后更新选中状态；只有 `selected_index` 真正变化时才派发
  `selected_index_changed`：

```rust
LayoutEvent::ButtonSlideRailSelectedIndexChanged { name, selected_index }
```

- 直接使用 `View` 的应用会收到窗口壳派发的：

```rust
AppEvent::ButtonSlideRailSelectedIndexChanged { name, selected_index }
```

- 拖动不改变选中项；
- 点击其他文本项目时，滑块在 220ms 内按 ease-out 阻尼平移到目标项目；
  动画期间 `Document.animating = true`，窗口壳用 16ms 定时器继续出帧；
- 指针停在滑轨上时，滚轮优先交给滑轨：向上滚选上一项、向下滚选下一项，
  效果等价于点击相邻项目；滑轨位于滚动容器里时也不会把滚轮传给容器；
- 滑轨自身的滚轮处理在 `AppLayout` 内部完成；直接使用 `View` 的应用收到
  `AppEvent::ButtonSlideRailWheel { name, delta }`（`delta < 0` 上一项，`delta > 0` 下一项），
  第一项继续向上 / 最后一项继续向下不变化、不派发事件；
- 选中状态由应用 / `AppLayout` 保存，每帧写回 `style.selected`；
- 当前不做悬停高亮、禁用态、图标；键盘导航已接入，但不画焦点框。

## 6. 后续完善

- 悬停 / 按下反馈；
- 禁用项与禁用颜色；
- 图标 + 文字项目；
- 键盘方向键 / Tab 导航（不使用焦点框）；
- 文字省略与超窄窗口处理。
