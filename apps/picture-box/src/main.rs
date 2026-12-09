//! 图片盒原型：本地 / 在线图片预览与基础变换。
//!
//! 页面布局在 `app.json`，图片盒本身是 `custom` 节点 `picture`，实现在 [`picture`]；
//! 本地文件 / http(s) 下载与解码在后台线程完成，结果经通道送回 UI 线程。

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod export;
mod fetch;
mod filters;
mod loader;
mod picture;

use cloud_ui::{AppLayout, run_native};

/// 右侧效果面板的独立布局；`app.json` 用 `subpage` 绑定。
const PAGES: &[(&str, &str)] = &[("pages/effects.json", include_str!("pages/effects.json"))];

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::new("warn"))
        .try_init();

    let layout = AppLayout::parse_with_sources(include_str!("app.json"), PAGES)?;
    let mut options = layout.window();
    options.minimum_width = Some(960.0);
    options.minimum_height = Some(600.0);
    run_native(options, app::App::new(layout))?;
    Ok(())
}
