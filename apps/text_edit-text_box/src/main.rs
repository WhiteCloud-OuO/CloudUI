//! 单行 `text_edit` / 多行 `text_box` 真机测试 demo。
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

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
