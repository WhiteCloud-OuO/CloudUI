# calendarbox

CalendarBox 复合控件 demo：下拉式日期按钮 + 内置日历辅助窗口。

```bash
cargo run --release -p calendarbox
```

- 前端页面：`src/app.json`
- 页面后端：`src/app.rs`
- 第一个 `calendar_box`（`date`）从日期模式开始；
- 第二个 `calendar_box`（`months`）用 JSON 的 `"month_mode": true` 验证初始月份模式；
- 今天的外圈跟随系统日期（样例不在 JSON 里固定 `today`）；
- 单击日历标题 `YYYY年MM月` 切换日期 / 月份模式；月份模式显示 3 列 × 4 行月份名称，
  标题变成 `YYYY年`；
- 单击月份切回日期模式并把当前月份改为该月；滚轮和 `<` / `>` 在日期模式切月、月份模式切年；
- 页面上的按钮通过 `AppLayout::set_calendar_month_mode` 外部切换第一个日历的模式，
  状态标签同时显示选中日期与当前模式，用来验证窗口内切换会写回控件状态；
- 页面上有两个日历：打开其中一个后再点另一个，当前辅助窗口会退休并转移到新按钮，
  内容重置为新日历自己的日期 / 月份模式。
