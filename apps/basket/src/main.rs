//! 篮子（basket）动态控件 demo：页面布局在 `app.json`，后端只处理文件事件与按钮。

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;

use cloud_ui::{AppLayout, run_native};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::new("warn"))
        .try_init();

    let layout = AppLayout::parse(include_str!("app.json"))?;
    let mut options = layout.window();
    options.minimum_width = Some(480.0);
    options.minimum_height = Some(340.0);
    run_native(options, app::App::new(layout))?;
    Ok(())
}
