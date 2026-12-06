//! CloudIME 设置页迁移到 Cloud UI 的框架 demo。
//!
//! 当前只搭壳：无边框窗口 + 自绘标题栏 + 顶部 `button_slide_rail` 导航 + 右侧占位页。
//! 具体设置页后续逐页迁移。

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;

use cloud_ui::{AppLayout, run_native};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::new("warn"))
        .try_init();

    let layout = AppLayout::parse(include_str!("app.json"))?;
    run_native(layout.window(), app::SettingsDemo::new(layout))?;
    Ok(())
}
