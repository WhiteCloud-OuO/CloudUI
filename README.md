# CloudUI

Windows 专用的自绘 UI 库。本仓库同时存放设计文档与可独立构建的 crate 代码：
窗口模型、控件、布局、渲染、主题、文本编辑与内置对话框。

- 只做 Windows，不引入 macOS / Linux 后端。
- 不包含具体宿主产品的业务逻辑；产品怎么用库，写在产品自己的仓库。
- 基本规则：应用界面尽可能写在 JSON（`AppLayout`）里，Rust 只保留状态、事件与交互逻辑；
  见 [BasicRules.md](BasicRules.md)。
- 设计文档入口：[docs/README.md](docs/README.md)。

## 代码

```text
crates/
  cloud-ui-core      页面树、布局约束与尺寸（无 Windows 依赖）
  cloud-ui-types     轻量 UI 数据类型（排布、序号样式、主题）
  cloud-ui-render    自绘渲染器：Document -> 位图
  cloud-ui           窗口壳、应用宿主、控件层、文本编辑、内置对话框
  cloud-ui/examples  hello.json（前端界面）+ hello.rs（后端逻辑）
apps/
  cloud-ui-demo      demo.json / p0.json / child.json（前端）+ 同名 .rs（后端）+ main.rs 入口
  quickfontbox       app.json（前端，font_box 节点）+ app.rs（后端）
  calendarbox        app.json（前端）+ app.rs（CalendarBox 日期 / 月份模式）
  quickcolorbox      app.json（前端，color_box 节点）+ app.rs（后端）
  activepanel        app.json / settings.json / notes.json（前端）+ app.rs（ActivePanel 窗口内浮层）
  settings-demo      app.json + pages/*.json（CloudIME 设置页 8 页原型）+ app.rs / main.rs
  message-dialogs    app.json + main.rs（MessageDialog 四种图标示例）
Images/SVG/          自绘标题栏使用的 SVG 图标
```

`cloud-ui` 默认不带任何可选特性，只提供通用窗口与控件能力；输入法专用的宿主模块、
键位映射参考与脚本窗口不在本仓库范围内。

## 构建

```bash
cargo check --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## 许可

Cloud UI 自身代码使用 MIT No Attribution（MIT-0），见 [LICENSE](LICENSE)。
随仓库分发或构建的第三方组件按各自许可证使用，见 [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md)。
