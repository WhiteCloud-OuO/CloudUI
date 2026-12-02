# activepanel

ActivePanel 窗口内浮层 demo：主页面 + 三份外部子页面 JSON。

```bash
cargo run --release -p activepanel
# 自绘文本编辑框（含 Windows IME 组合串 / 候选窗）：
cargo run --release -p activepanel --features self-drawn-text
```

- 主页面：`src/app.json`
- 窗口使用自绘标题栏（`decorations: "none"`），不是 Windows 标准标题栏；拖动标题栏空白处移动窗口。
- 子页面：`src/settings.json`（展开状态，标题绑定 `{{panel_title}}`，可关闭）、
  `src/advanced.json`（嵌套在设置面板里）、`src/notes.json`（初始收缩成胶囊）
- 页面后端：`src/app.rs`

要点：

- 子页面 `src` 相对布局文件；demo 用 `include_str!` 内嵌，走
  `AppLayout::parse_with_sources`，不依赖运行目录；
- 子页面控件名、radio group、custom 名统一加 `settings/` 前缀，事件里也是带前缀的名字；
  嵌套面板 `settings/advanced` 的控件再加一层前缀；
- 子页面与主页面共享同一份 `data`：`settings` 的编辑框把内容写回主页面的 `note`；
- 拖动标题栏移动；四边 / 四角缩放并显示缩放光标；拖动会吸附窗口与其他面板边缘，
  拖到左右 / 顶部边缘释放会停靠成半屏 / 铺满；
  点右上角减号收缩为 64 × 28、圆角 12 的胶囊，再点胶囊右侧加号恢复收缩前的宽高；
  面板与胶囊共用圆角边框；
- 点过面板后方向键移动（Shift 加快），Ctrl + 方向键缩放；
- 面板按最近一次按下排序，后按下的盖在前面；窗口缩小时位置与尺寸重新夹紧；
- 面板顺序 / 位置 / 尺寸 / 收缩 / 可见性保存到 `%APPDATA%\CloudUI\activepanel-panels.json`，
  下次启动自动恢复；停靠 / 展开 / 收缩有 160ms 动画，展开时先长外框，内容随后淡入；
- 主页面按钮通过 `set_active_panel_collapsed` / `set_active_panel_rect` 操作面板，
  状态标签显示 `LayoutEvent::ActivePanelChanged` / `ActivePanelLayerChanged`
  与子页面列表事件；
- 子页面内容超出面板时在面板内滚动；嵌套面板 `advanced` 随设置面板内容一起裁剪 / 滚动；
- Esc 关闭窗口。
