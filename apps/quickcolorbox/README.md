# quickcolorbox

QuickColorBox 复合控件 demo：下拉式颜色按钮 + 内置调色辅助窗口。

```bash
cargo run --release -p quickcolorbox
```

- 前端页面：`src/app.json`
- 页面后端：`src/app.rs`
- 控件与辅助窗口：`src/quickcolorbox.rs`（辅助窗口布局内置，不需要用户另写 JSON / View）
- 按钮文字是强制大写的十六进制颜色：
  - `use_opacity = false`：`#RRGGBB`
  - `use_opacity = true`：`#AARRGGBB`
- 辅助窗口：
  - 左上角 170 × 170 自绘面板（背景透明），内部 160 × 160 HSV 圆形色盘，支持单击 / 拖动选色；
  - 在色盘上按下鼠标左键时隐藏系统鼠标指针；拖动到色盘外恢复，拖回色盘内再次隐藏，松开后恢复；
  - 右上角 260 × 34 圆角颜色预览（自绘面板）：底部铺白 / 淡灰透明栅格，RGBA 颜色叠在栅格上，
    alpha 越低透出的栅格越明显；不绑定事件、没有 hover / 按下变色；
  - 预览按钮下方 10 像素开始是 R / G / B / A 滑轨，每条滑轨范围 0–255，滑块统一使用主题缺省颜色；
  - 每个通道一个只允许数字的编辑框，整数范围 0–255；
  - `use_opacity = false` 时隐藏 alpha 滑轨和 alpha 编辑框，窗口高度同步缩短。
- 主页面复选框可以切换 `use_opacity`，用来验证按钮格式和辅助窗口布局。

当前是示例版本：色盘按 HSV 明度 1 绘制，选色也只取明度 1；更细的明度 / 色盘交互后续再完善。
