//! `window-animation` 原型：窗口出现 / 销毁时的高度过渡。
//!
//! 出现：客户区高度从 1 点长到目标高度；销毁：先缩回 1 点再关窗。
//! 高度直接通过每帧文档高度驱动（分层窗口贴图会按位图尺寸改变窗口大小），
//! 不额外调用 `SetWindowPos`。

mod app;

use cloud_ui::{AppLayout, run_native};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::new("warn"))
        .try_init();

    let layout = AppLayout::parse(include_str!("app.json"))?;
    run_native(layout.window(), app::App::new(layout))?;
    Ok(())
}
