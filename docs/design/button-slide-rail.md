# 按钮滑轨 `button_slide_rail`

用于一组互斥的文字选项，例如设置程序的左侧导航。外观是「胶囊轨道 + 选中滑块」，
但交互是**单击切换**，不是拖动。

当前只在 Rust `View` 侧提供，还没有 `AppLayout` JSON 节点。

## 1. 结构

从上到下 / 从后到前：

1. 外层圆角矩形边框：`border` + `border_width`；
2. 内部圆角填充：`background`；
3. 每个文本项目：`list[i]`，居中绘制；
4. 选中项滑块：`thumb`，按项目矩形内缩 `thumb_inset` 绘制；
5. 选中项文字再绘制一次：`selected_text_color`，保证滑块不透明时文字仍可读。

项目和滑块都使用圆角矩形；轨道圆角由 `radius` 控制，内部项目圆角随边框 / 内边距收缩。

## 2. 样式字段

`ButtonSlideRailStyle`：

| 字段 | 说明 |
|---|---|
| `list: Vec<String>` | 文本项目；顺序就是点击下标 |
| `selected: usize` | 当前选中项；越界夹到最后一项 |
| `vertical: bool` | `true` 纵向（左侧导航），`false` 横向 |
| `width` | 纵向总宽；横向时由项目数自动计算 |
| `height` | 横向总高；纵向时由项目数自动计算 |
| `item_size` | 主轴方向每项尺寸：纵向是高度，横向是宽度 |
| `padding` | 轨道内边距 |
| `gap` | 项目间距 |
| `radius` | 外框圆角 |
| `border` / `border_width` | 外框颜色 / 线宽 |
| `background` | 内部填充色 |
| `thumb` / `thumb_inset` | 选中滑块颜色 / 相对项目矩形的内缩 |
| `text_size` | 文字字号 |
| `text_color` / `selected_text_color` | 普通 / 选中文字色 |

`ButtonSlideRailStyle::total_size()`：

- 纵向：宽 = `width`，高 = `item_size × list.len() + gap × (n-1) + padding × 2`；
- 横向：高 = `height`，宽按同一公式计算。

`Theme::button_slide_rail()` 提供颜色 / 字号 / 圆角默认值，页面只需要填 `list`、`selected`、
`width` / `height` 和 `item_size`。

## 3. 交互与事件

- 每个项目登记一个区域：`{name}.button_slide_rail.{index}`；
- 区域 handler：`button_slide_rail_index = "{name}\u{1f}{index}"`；
- 窗口壳在鼠标按下时派发：

```rust
AppEvent::ButtonSlideRailChanged { name, index }
```

- 拖动不改变选中项；
- 选中状态由应用保存，每帧写回 `style.selected`；
- 当前不做悬停高亮、键盘焦点、禁用态、图标。

## 4. 示例

```rust
let mut rail = theme.button_slide_rail();
rail.list = vec!["输入".to_owned(), "候选".to_owned(), "词库".to_owned()];
rail.selected = self.page;
rail.width = 196.0;
rail.item_size = 40.0;
ui.button_slide_rail("settings-nav", rail);
```

事件：

```rust
AppEvent::ButtonSlideRailChanged { name, index } if name == "settings-nav" => {
    self.page = index;
}
```

## 5. 后续完善

- 悬停 / 按下反馈；
- 滑块过渡动画；
- 禁用项与禁用颜色；
- 图标 + 文字项目；
- 键盘方向键 / Tab 焦点；
- 横向分段控件模式与文字省略；
- 需要时增加 `AppLayout` JSON 节点。
