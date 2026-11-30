# BasicRules.md

本文件是 Cloud UI 的基本规则：仓库级约定与不能违反的架构方向。

## 前后端分离

- 应用界面设计**尽可能写在 JSON 文件里**（`AppLayout`）：窗口标题 / 尺寸、页面树、容器、控件、静态文字与 `{{...}}` 数据绑定都属于前端。
- Rust 文件只保留**后端交互逻辑**：`Application` 状态、`Application::update` 里的事件处理、主题切换、对话框、数据来源；`Application::view` 只准备这一帧的数据并调用 `AppLayout::build`。
- 能写成 JSON 的应用页面不要为了省事退回 Rust 手搭 `View`。JSON 加载器缺的节点类型应扩展 `AppLayout`，而不是在 Rust 里长期复制一份界面。
- 例外：库内部控件测试、渲染 / 画布级原型、动态内容暂时无法用 JSON 表达的部分可以直接使用 `View`；例外应尽量局限在测试或临时原型里。
- 布局格式、加载 API、数据绑定和当前支持的节点见 [docs/design/app-layout.md](docs/design/app-layout.md)。
