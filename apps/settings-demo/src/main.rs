//! CloudIME 设置页迁移到 Cloud UI 的框架 demo。
//!
//! 当前只搭壳：无边框窗口 + 自绘标题栏 + 左侧 `button_slide_rail` 导航 + 右侧占位页。
//! 具体设置页后续逐页迁移。

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;

use cloud_ui::{WindowOptions, run_native};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::new("warn"))
        .try_init();

    let options = WindowOptions {
        title: "CloudIME 设置（Cloud UI 原型）".to_owned(),
        size: (960.0, 680.0),
        min_size: Some((720.0, 520.0)),
        allow_resize: true,
        caption_height: Some(36.0),
        ..WindowOptions::default()
    };
    run_native(options, app::SettingsDemo::new())?;
    Ok(())
}
