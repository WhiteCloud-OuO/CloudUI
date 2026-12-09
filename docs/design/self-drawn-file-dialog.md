# 自绘文件对话框（未来方案）

状态：**未来方案，尚未实现**。

当前设置程序暂时使用系统自带的 `IFileOpenDialog` / `IFileSaveDialog`
（应用侧封装），不自绘文件对话框。本文只记录以后要做时 CloudUI 侧的实施方案，
不改变当前“文件选择走系统对话框”的决定。

## 1. 结论与边界

`IFileOpenDialog` / `IFileSaveDialog` 是 Shell 提供的 COM **接口**，背后是系统自己的
模态窗口。它们可以配置标题、过滤器、初始目录并返回路径，但**不能嵌入 CloudUI 窗口树，
也不能替换绘制**。因此：

- 继续用系统对话框：CloudUI 只做薄封装；
- 做 CloudUI 自绘文件对话框：文件浏览 UI 必须自己实现，不能依赖这两个接口来绘制。

本文只讨论**自绘本地文件对话框**，目标不是完整复刻资源管理器或 `IFileDialog` 的
Shell 命名空间。Shell 虚拟目录、MTP、OneDrive 占位文件、第三方 Shell 扩展不在第一版范围。

## 2. 目标

提供与 CloudUI 其它内置对话框一致的同步模态 API：

- 打开文件：单选 / 多选；
- 保存文件：文件名、默认扩展名、覆盖确认；
- 本地文件系统浏览：目录进入、上一级、地址栏、常用位置、驱动器；
- 扩展名过滤器；
- 键盘可操作：Tab、方向键、Enter、Esc、文件名编辑 / IME；
- 失败可恢复：无权限、路径不存在、网络路径超时、目录过大；
- 不阻塞 UI：目录枚举和元数据读取走后台线程。

## 3. 非目标

第一版明确不做：

- Shell 虚拟文件夹、库、MTP / 手机设备、OneDrive 占位文件；
- 第三方 Shell 扩展、缩略图 / 预览窗格；
- 压缩包内浏览；
- 系统右键菜单、拖放移动 / 复制；
- 多窗口文件操作、后台复制队列；
- 深色主题（CloudUI 当前只有浅色）；
- 完整复刻系统文件对话框的所有快捷键和细节。

这些能力如果需要，必须另立方案，不能在第一版里用“以后再补”掩盖风险。

## 4. 建议模块

放在 `crates/cloud-ui/src/dialog/file/`，由 `dialog` 模块内部访问现有的
`BlockingPanel`：

```text
dialog/
  file/
    mod.rs        FileDialog / FileDialogMode / FileFilter / 返回类型
    model.rs      FileDialogState、Entry、目录加载、过滤器、排序
    view.rs       每帧 Document 构建、按钮 / 列表 / 路径栏
    shell.rs      已知文件夹、驱动器、文件属性、可选图标
    worker.rs     后台目录读取与结果队列
    tests.rs      状态、过滤、排序、保存扩展名、键盘
```

原则：

- `FileDialog` 对外是类，内部持有 `FileDialogState`；
- UI 用 `View` / `Document` 构建，不强制走 `AppLayout` JSON；
- 它是内置对话框，和 `MessageDialog` / `TextInputDialog` 同级，放在 `dialog` 下；
- 不在 `apps` 里实现通用文件浏览器，避免以后重复。

## 5. 公共 API

```rust
pub struct FileDialog {
    mode: FileDialogMode,
    title: String,
    filters: Vec<FileFilter>,
    selected_filter: usize,
    multiple: bool,
    initial_directory: Option<PathBuf>,
    initial_file_name: String,
}

pub enum FileDialogMode {
    Open,
    Save,
}

pub struct FileFilter {
    pub name: String,
    /// 小写扩展名，不带 `.`；空列表 = 所有文件。
    pub extensions: Vec<String>,
}

pub enum FileDialogError {
    Io(std::io::Error),
    InvalidPath(PathBuf),
    Dialog(windows::core::Error),
}

impl FileDialog {
    pub fn open() -> Self;
    pub fn save() -> Self;
    pub fn title(mut self, title: impl Into<String>) -> Self;
    pub fn filter(mut self, name: impl Into<String>, extensions: &[&str]) -> Self;
    pub fn filters(mut self, filters: Vec<FileFilter>) -> Self;
    pub fn multiple(mut self, multiple: bool) -> Self;
    pub fn initial_directory(mut self, path: impl Into<PathBuf>) -> Self;
    pub fn file_name(mut self, name: impl Into<String>) -> Self;

    /// `Ok(None)` = 用户取消；`Ok(Some(paths))` = 选中结果。
    pub fn show(self) -> Result<Option<Vec<PathBuf>>, FileDialogError>;
}
```

保存模式约定只返回一个路径；如果以后需要“保存多个”，单独加 API，不把 `Vec` 语义混进保存。

## 6. 状态模型

```rust
pub(crate) struct FileDialogState {
    mode: FileDialogMode,
    current_dir: PathBuf,
    history: Vec<PathBuf>,
    history_index: usize,
    entries: Vec<Entry>,
    selected: Vec<usize>,
    filters: Vec<FileFilter>,
    selected_filter: usize,
    path_edit: String,
    file_name: String,
    loading: bool,
    error: Option<String>,
    sidebar: Vec<SidebarItem>,
}

pub(crate) struct Entry {
    path: PathBuf,
    name: String,
    is_dir: bool,
    size: u64,
    modified: Option<SystemTime>,
    hidden: bool,
    /// 第一版可以为 `None`，用统一文件夹 / 文件图标。
    icon: Option<Arc<Pixmap>>,
}
```

`selected` 存逻辑条目下标，切换目录 / 过滤时清空；`history` 只保留目录，返回 / 前进按钮
先做“上一级 + 后退”就够，前进可以第二版补。

## 7. 界面结构

建议固定尺寸约 `760 × 520`，内部结构：

```text
+--------------------------------------------------------------+
| 标题                                                         |
+--------------+-----------------------------------------------+
| 常用位置      |  [上一级] [刷新]  地址栏 / 面包屑             |
|  桌面        |-----------------------------------------------|
|  文档        |  文件列表（多选）                             |
|  下载        |  名称                  类型     大小   修改时间 |
|  图片        |  ...                                          |
|  音乐        |                                               |
|  视频        |                                               |
|  此电脑      |                                               |
|   C:         |                                               |
|   D:         |                                               |
+--------------+-----------------------------------------------+
| 过滤器 [所有文件 v]   文件名 [________________] [打开/保存] [取消] |
+--------------------------------------------------------------+
```

第一版列表可以先用 `list_box` 的静态行模板：

- 左侧文件夹 / 文件图标；
- `title` = 文件名；
- `detail` = `类型 · 大小 · 修改时间`；
- `multiple` 控制多选；
- 当前目录用 `current_dir` 的条目重新生成模板数据。

后续如果要做真正的多列排序 / 列宽调整，再引入专用的文件列表控件；不要一开始就
在 `table` 上硬堆文件系统逻辑。

## 8. 交互规则

### 打开模式

- 单击行选中 / 取消选中；
- 双击目录进入；双击文件返回；
- 没有双击能力时，第一版用「打开」按钮打开选中项，目录也可通过按钮进入；
- 选中文件后按 Enter = 打开；
- Esc / 取消 = 取消；
- 多选时「打开」返回全部已选文件。

当前 `list_box` 只提供单击 action，没有行双击事件。第一版可以：

- 用单击选择 + 底部「打开」按钮；
- 或在 `list_box` 增加 `double_click` handler，作为后续增强。

推荐先做前者，避免为了文件对话框改 `list_box` 的点击语义。

### 保存模式

- 文件名编辑框默认 `initial_file_name`；
- 过滤器决定默认扩展名；
- 用户输入的名字没有扩展名时补当前过滤器第一个扩展名；
- 目标已存在时用 `MessageDialog` 确认覆盖；
- 保存只返回一个路径，父目录必须存在且可写。

### 路径栏

- 输入完整路径后 Enter 跳转；
- 支持 `%USERPROFILE%` 这类环境变量展开（第一版可只支持绝对路径）；
- 非法路径保留输入并显示错误，不退出对话框；
- 上一级到根目录后禁用按钮。

### 过滤器

- `FileFilter.extensions` 为空 = 所有文件；
- 过滤只影响文件，不影响目录；
- 保存时按当前过滤器补扩展名；
- 不做复杂通配符 / 正则，第一版只按扩展名比较。

### 排序

第一版固定：

1. 目录在前；
2. 名称不区分大小写升序；
3. 隐藏文件默认不显示，后续可加开关。

不做点击列头排序，避免第一版扩散。

## 9. 文件系统与 Shell API

第一版数据来源：

- `std::fs::read_dir` / `DirEntry::metadata`：名称、目录、大小、修改时间；
- `std::fs::metadata` 或 `GetFileAttributesW`：隐藏属性；
- `GetLogicalDrives` + `GetDriveTypeW`：此电脑驱动器；
- `SHGetKnownFolderPath`：桌面、文档、下载、图片、音乐、视频；
- 路径统一用 `PathBuf`；显示时用 `to_string_lossy`，避免非法 UTF-16 路径崩溃。

第一版**不依赖** `IFileOpenDialog` / `IFileSaveDialog` 获取内容；它们是系统 UI 接口，
不是文件系统枚举 API。

可选第二版：

- `SHGetFileInfoW` / `SHGetStockIconInfo` 取系统文件图标；
- `IShellItem` / `IShellFolder` 支持 Shell 虚拟目录；
- `IFileDialog` 只作为“切换到系统对话框”的备选，不再参与自绘。

## 10. 后台加载

目录枚举不能阻塞 UI：

- 进入目录时创建 `LoadJob { dir, request_id }`；
- 后台线程 `read_dir` + metadata，结果发到 `mpsc`；
- 对话框用一个短定时器 / 自定义消息轮询结果；
- `request_id` 防止快速切换目录时旧结果覆盖新结果；
- 加载中显示“正在读取…”，保留路径栏可操作；
- 失败显示错误行，不关闭对话框。

需要在 `BlockingPanel` 或文件对话框自己的宿主里补一个轻量的“tick / 用户消息”机制。
不能直接使用 `Context::dispatcher()`：模态文件对话框不是普通 `AppWindow`。

第一版可以限制单目录显示条数（例如 5000 条）并提示“目录过大”；后续再为文件列表做
虚拟化，不能每帧为所有条目建 View。

## 11. 模态宿主与焦点 / IME

复用 `dialog::blocking::BlockingPanel`：

- `open_with` 提供 `Document`、按钮映射和事件回调；
- `DialogHandle::set_document` 支持导航后刷新；
- 现有 `TextInputDialog` 已经验证了文本编辑、焦点、IME 和消息过滤的接入方式；
- 文件名 / 地址栏复用 `TextEditField` / 自绘编辑框，不新建输入框逻辑；
- 关闭时释放焦点并恢复 owner。

文件对话框比消息框多出“连续状态更新”，因此需要确认 `BlockingPanel` 的 `on_event`
能否覆盖列表点击、滚轮、路径栏编辑和键盘；如果不够，抽出一个通用的
`BlockingDocumentHost`，不要让 `FileDialog` 复制一套消息循环。

## 12. 测试与 demo

### 单元测试

- 目录进入 / 上一级 / 地址栏跳转；
- 过滤扩展名、目录不被过滤；
- 目录优先、名称排序；
- 多选 / 单选结果；
- 保存扩展名补全；
- 覆盖确认分支；
- 取消返回 `Ok(None)`；
- 权限错误 / 路径不存在；
- 旧 `request_id` 不覆盖新目录。

### UI 测试 / demo

- `apps/cloud-ui-demo` 增加一个“自绘文件对话框”按钮；
- 用当前目录、临时目录、包含子目录和多种扩展名的测试目录演示；
- 手测 125% / 150% / 200% DPI、长路径、无权限目录；
- 确认 Esc / Enter / Tab / IME / 多选都正常。

## 13. 分阶段实施

### 阶段 1：本地打开 / 保存 MVP

- `FileDialog` API、状态模型；
- 常用位置 + 驱动器侧栏；
- 地址栏、上一级、刷新；
- 本地目录列表（`list_box`，多选）；
- 扩展名过滤；
- 打开 / 保存、覆盖确认；
- 键盘与错误状态；
- 测试与 demo。

这是唯一建议先做的阶段。

### 阶段 2：体验与性能

- 文件图标（Shell stock icons）；
- 列排序、隐藏文件开关；
- 双击打开；
- 目录虚拟化 / 大目录；
- 历史前进 / 后退；
- 最近访问位置。

### 阶段 3：Shell 命名空间（可选）

- `IShellItem` / `IShellFolder`；
- 库、OneDrive、MTP、网络位置；
- 与系统 `IFileDialog` 的能力对齐。

阶段 3 的复杂度和风险远高于前两阶段，必须在真实需求出现后再评估。

## 14. 风险

- **虚拟化**：文件目录可能很大，`list_box` 当前的行模板构建方式不能直接扛；
- **Shell 语义**：只用 `std::fs` 会缺少系统文件对话框的虚拟目录、占位文件、网络位置；
- **IME / 焦点**：文件名与路径栏的编辑、Tab 顺序、模态宿主需要完整复用现有机制；
- **多显示器 / DPI**：模态窗口定位、列表行高、图标尺寸；
- **长路径 / UNC / 权限**：错误必须可恢复，不能 panic；
- **视觉一致性**：自绘列表和滚动条已经可以统一，但文件图标、列宽、路径面包屑仍需要设计确认。

## 15. 与当前方案的关系

当前设置程序：

- 文件选择暂时使用系统 `IFileOpenDialog` / `IFileSaveDialog`（应用侧封装）；
- 颜色 / 字体选择使用 `color_box` / `font_box`；
- 本文方案**暂不实现**，也不进入 CloudUI 公开 API。

以后如果设计明确要求自绘文件对话框，再按阶段 1 开始；不要先做一个半成品，
再在 Shell 虚拟目录、虚拟化或键盘体验上返工。
