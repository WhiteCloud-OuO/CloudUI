# BasicRules.md

本文件是 Cloud UI 的基本规则：仓库级约定与不能违反的架构方向。

## 前后端分离

- 应用界面设计**尽可能写在 JSON 文件里**（`AppLayout`）：窗口标题 / 尺寸、页面树、容器、控件、静态文字与 `{{...}}` 数据绑定都属于前端。
- Rust 文件只保留**后端交互逻辑**：`Application` 状态、`Application::update` 里的事件处理、主题切换、对话框、数据来源；`Application::view` 只准备这一帧的数据并调用 `AppLayout::build`。
- 能写成 JSON 的应用页面不要为了省事退回 Rust 手搭 `View`。JSON 加载器缺的节点类型应扩展 `AppLayout`，而不是在 Rust 里长期复制一份界面。
- 例外：库内部控件测试、渲染 / 画布级原型、动态内容暂时无法用 JSON 表达的部分可以直接使用 `View`；例外应尽量局限在测试或临时原型里。
- 布局格式、加载 API、数据绑定和当前支持的节点见 [docs/design/app-layout.md](docs/design/app-layout.md)。

## 页面与文件

- 一个页面的布局写在一个 JSON 文件里，不按控件 / 区域拆成多份；当前 `AppLayout` 的一个 JSON 对应一个窗口的根页面。
- 多窗口各自加载自己的布局文件，不把多个窗口塞进同一份 JSON。
- 建议对应这个页面布局的后端逻辑 Rust 文件与布局文件**同名（不含后缀）**：
  `cloud-ui.json` ↔ `cloud-ui.rs`；目录可以不同，但文件主名保持一致，方便按页面成对查找和修改。
