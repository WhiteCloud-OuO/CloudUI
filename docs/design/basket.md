# 篮子（`basket`）动态控件

状态：已实现（CloudUI 主仓库原型；`AppLayout` 节点 + `View` 绘制 + `basket` 文件内核）。

篮子是一个接受外部拖放文件（资源管理器等）的区域：圆角矩形底色、圆角矩形边框和一段居中提示文字。
文件进入篮子后，篮子持有它的占用句柄并分配一个唯一标识符（字符串），直到 `discard` / `clear`
（或窗口 / 布局销毁）才释放。

## JSON 节点

```json
{
  "type": "basket",
  "name": "drop",
  "width": 240,
  "height": 140,
  "max_capacity": 1,
  "filter": ["txt", "md"],
  "border_color": "border",
  "border_width": 1,
  "border_dash": true,
  "fill_color": "surface",
  "text": "把文件拖到这里",
  "text_color": "muted",
  "text_font": { "name": "Microsoft YaHei", "size": 14, "style": "normal" },
  "events": { "files_dropped": "on_files_dropped" }
}
```

| 字段 | 缺省 | 说明 |
|---|---|---|
| `name` | 必填 | 控件名；全页唯一（含列表 / 组合框 / 颜色框等状态控件的唯一性校验） |
| `max_capacity` | `1` | 最大文件数（`0`–`65535`）；`0` 表示禁用（不接收拖入、按下不命中、整体转灰半透明） |
| `filter` | `[]` | 扩展名过滤器：空列表接受任何文件；每项写 `"txt"` / `".txt"` / `"*.txt"` 都按 `txt`（不区分大小写）比较；`"*"` 接受任何文件；不符合的文件静默跳过 |
| `border_color` | 主题 `border` | 边框颜色（颜色 token 或 `#RRGGBB` / `#AARRGGBB`） |
| `border_width` | `1` | 边框线宽（物理像素，正数至少 1px，不随 DPI 缩放），`0` 不画边框 |
| `border_dash` | `true` | `true` 画虚线（约 6 物理像素实线 + 4 物理像素空白），`false` 画实线圆角边框 |
| `fill_color` | 主题 `surface` | 圆角矩形区域填充色 |
| `text` | `""` | 居中提示文字；支持 `{{path}}` 文本绑定 |
| `text_color` | 主题 `muted` | 提示文字颜色 |
| `text_font` | 14pt 常规、主题默认字族 | 字体属性：对象 `{ name/family?, size?, style? }`（`style`：`normal` / `bold` / `italic` / `bold_italic`），或只写字体名字符串 |

节点支持通用尺寸 / flex / `visible` / `events` 属性；缺省填满父容器。控件名 `basket` 参与
`active_panel` / 表格子页面等名字前缀机制。

## 文件模型与占用

- 拖入的文件必须是普通文件；打开时用 `CreateFileW` 申请读写权限、共享模式只允许其它程序读
  （`FILE_SHARE_READ`）：本进程可读写，其它程序只能只读打开，不能写入 / 删除 / 移动，直到
  `discard` / `clear` 或篮子被销毁。
- 如果文件已经被其它程序以写方式占用，`CreateFileW` 共享冲突：忽略该文件并发出警告事件
  （`LayoutEvent::BasketWarning`，同时记 `tracing::warn!` 日志）；同一次拖放的其它文件继续处理。
- 每个收下的文件分到唯一标识符（字符串，当前形如 `file-1`、`file-2`……），保存在
  `HashMap<String, BasketFile>` 中；`LayoutEvent::BasketFilesDropped` 里给出 `id` / `path` / `name`。
- 文件内容在内存里按需加载：第一次读 / 写 / 复制时从占用的句柄读入 `Vec<u8>`；`save_file` 只改
  内存缓冲并标记脏，不改磁盘；`reload` 取消内存更改重新从文件系统读；`synchronize` 先把路径重新
  打开核对卷序列号 + 文件索引，路径被删除 / 移动 / 替换成别的文件时返回
  `BasketError::FileNotFound`，否则把内存写回文件并 `flush` + `sync_all`。
- `discard(id, save_changes)`：`save_changes == true` 先保存（失败则保留文件并返回错误），然后移除
  文件并释放占用；`false` 直接丢弃更改并释放。
- `clear(save_changes)`：`true` 先逐个保存，任一失败则全部保留并返回错误；全部成功后清空。

## 读写方式（`BasketIoMode`）

| 模式 | 读结果 / 写输入 |
|---|---|
| `BasketIoMode::Stream` | `BasketFileData::Stream(BasketStream)`；内存字节流，实现 `Read + Write + Seek`，游标在开头 |
| `BasketIoMode::Text` | `BasketFileData::Text(String)`；UTF-8 文本（读非 UTF-8 返回 `InvalidUtf8`） |
| `BasketIoMode::Binary` | `BasketFileData::Binary(Vec<u8>)`；原始字节 |

`read_file` / `save_file` 作用于当前 `pick_up` 选中的文件；没有先拿出来返回 `NoPickedFile`。
`save_file(mode, data)` 的 `mode` 必须与 `data` 的种类一致（否则 `ModeMismatch`）。

## 方法（`Basket`，以及 `AppLayout` 的同名 `basket_*` 包装）

```rust
basket.discard(id, save_changes)?;          // 丢弃文件
basket.reload(id)?;                         // 取消更改并重新加载
basket.clear(false)?;                       // 清空（false = 不保存，缺省语义）
basket.clone_to_file(id, absolute_path)?;   // 按当前逻辑内容复制副本
basket.pick_up(id)?;                        // 拿出（选中）文件
basket.read_file(BasketIoMode::Text)?;      // 读当前拿出的文件
basket.save_file(BasketIoMode::Binary, BasketFileData::Binary(bytes))?; // 只写内存
basket.synchronize(id)?;                    // 把内存写回文件系统
```

`AppLayout` 提供 `basket(name)` / `basket_mut(name)` / `basket_files(name)` / `basket_picked(name)`，
以及 `basket_discard` / `basket_reload` / `basket_clear` / `basket_clone_to_file` / `basket_pick_up` /
`basket_read_file` / `basket_save_file` / `basket_synchronize`（找不到篮子时返回
`BasketError::UnknownBasket`）。

## 属性与运行期修改

`Basket::max_capacity() / set_max_capacity(u16)`、`filter() / set_filter(Vec<String>)`；
`max_capacity == 0` 时 `is_disabled() == true`，不再接收拖入、绘制转灰半透明。

## 事件

- `LayoutEvent::BasketFilesDropped { name, files: Vec<BasketFileInfo> }`：一次拖放成功收下至少一个
  文件时由 `AppLayout::update` / `take_events` 送回；`files` 只含本次新收下的文件（按拖入顺序）。
- `LayoutEvent::BasketWarning { name, path, message }`：文件被占用等忽略时的警告。
- JSON 节点 `events` 表可写 `"files_dropped": "on_files_dropped"`，应用用
  `layout.handler(control, "files_dropped")` 取处理器名；事件在 `AppEvent::FilesDropped` 经过
  命中测试后由 `AppLayout` 内部处理并转成上述 `LayoutEvent`（不把原始 `FilesDropped` 再派给控件）。

## 窗口拖放接入

`cloud-ui` 的窗口壳在创建窗口时调用 `DragAcceptFiles(hwnd, true)`，并为提权场景放行
`WM_DROPFILES` / `WM_COPYDATA` 与 `WM_COPYGLOBALDATA` 消息（`ChangeWindowMessageFilterEx`）。
`wndproc` 收到 `WM_DROPFILES` 时用 `DragQueryFileW` 取出路径、`DragQueryPoint` 取客户区坐标，
换算成内容点坐标后派发 `AppEvent::FilesDropped { x, y, paths }`。`AppLayout::handle_at` 拦截该事件，
优先检查最上层可见 `active_panel` 子页面，再检查当前页面的篮子；只有启用的篮子命中区域才处理。
