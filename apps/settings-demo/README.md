# settings-demo

CloudIME 设置页迁移到 Cloud UI 的原型。目标是把现有 WinUI 3 设置程序（`CloudIME/apps/windows/settings`）
的 8 个页面逐页做成 JSON 前端 + Rust 后端，确认没有页面必须依赖 `custom` 或退回 Rust 手搭 `View`。

## 运行

```bash
cargo run -p settings-demo
```

窗口位置记在 `%LOCALAPPDATA%\CloudUI\settings-demo-window.json`。

## 结构

| 文件 | 内容 |
|---|---|
| `src/app.json` | 窗口、横向 `button_slide_rail` 导航（文字 + emoji 前缀）、8 个 `scrollable_page` 子页面 |
| `src/pages/*.json` | 每页一份布局，`subpage` 绑定到导航页 |
| `src/app.rs` | 演示状态、`LayoutEvent` 路由、页面高度与 Esc 关闭 |
| `src/main.rs` | 加载内嵌页面、窗口图标 / 位置记忆、布局校验测试 |

## 现状

界面方案已定：顶部横向导航 + emoji 前缀、固定浅色、自绘标题栏；最小客户区 680×580，导航字号 12、高度 40。

8 页都可操作，但**数据全部是演示值**：

- 输入：输入方案下拉 + 三套方案面板（`visible` 切换）、模糊音 / 符号映射 / 成对补全、状态提示；
- 候选：排布、滑轨、四个 `font_box`、程序名单（`table.row_template` + 文本输入 + 增删）；
- 词库：第三方词库表格 + 移除 / 导入（导入按钮只往演示列表里加一条）；
- 短语：5 列表格 + 分页 + 增删改表单（多行 `text_box`、`integer_range`）；
- 主题：21 个 `color_box`（含 alpha）+ 预览图 + 新建 / 应用 / 导入 / 导出（只改状态文案）；
- 脚本：脚本表格（开关 / 删除 / 编辑）+ 在线脚本加载与获取 + 全局热键；
- 调试：统计表 + 7 个开关 + 线程数滑轨 + 日志 / 数据目录按钮组。

未接：`config.toml` / `use_input_scheme.cfg`、真实词库 / 短语 / 主题 / 脚本文件、系统文件对话框、
脚本在线获取与日志打包等后台任务、主题预览的真实渲染。这些在 CloudIME 本仓库逐页迁移时接。

## 校验

`cargo test -p settings-demo` 会加载全部页面并跑 `AppLayout::validate_data`：JSON 写错或漏掉 data 字段
会直接给出路径与期望类型，不必开窗口才发现。
