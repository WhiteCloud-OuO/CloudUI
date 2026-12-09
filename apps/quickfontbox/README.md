# quickfontbox

QuickFontBox 复合控件 demo：下拉式按钮 + 内置字体辅助窗口。

```bash
cargo run --release -p quickfontbox
```

- 前端页面：`src/app.json`（`font_box` 节点）
- 页面后端：`src/app.rs`
- 控件与辅助窗口：`cloud-ui` 的 `QuickFontBox`（辅助窗口布局内置，不需要用户另写 JSON / View）
- 字体列表来自 DirectWrite 的系统字体枚举；
- 辅助窗口包含字体列表、字号（数字，最小 7）、粗体 / 细体 / 斜体 / 下划线 / 删除线复选框和
  “示例文字”预览；
- 所有控件的默认字体跟随 Cloud UI 的界面字体：更纱黑体 UI SC，缺失时微软雅黑；
  “示例文字”预览随所选字体变化；
- 修改字号 / 字型不会收起辅助窗口；B/S 互斥，全部不选时代码为 `N`；
- 页面上有两个字体框：打开其中一个后再点另一个，当前辅助窗口会退休并转移到新按钮，
  内容重置为新按钮自己的字体选择。
