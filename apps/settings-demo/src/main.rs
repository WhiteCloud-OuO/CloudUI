//! CloudIME 设置页迁移到 Cloud UI 的框架 demo。
//!
//! 当前只搭壳：无边框窗口 + 自绘标题栏 + 顶部 `button_slide_rail` 导航 + 8 个子页面。
//! 每个设置页是 `pages/` 下的独立 JSON，由 `scrollable_page.subpage` 绑定。

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;

use cloud_ui::{AppLayout, run_native};

/// 子页面文件（相对 `app.json`）；demo 用 `include_str!` 内嵌，不依赖运行目录。
const PAGES: &[(&str, &str)] = &[
    ("pages/input.json", include_str!("pages/input.json")),
    (
        "pages/candidates.json",
        include_str!("pages/candidates.json"),
    ),
    (
        "pages/dictionary.json",
        include_str!("pages/dictionary.json"),
    ),
    ("pages/phrases.json", include_str!("pages/phrases.json")),
    ("pages/translate.json", include_str!("pages/translate.json")),
    ("pages/theme.json", include_str!("pages/theme.json")),
    ("pages/scripts.json", include_str!("pages/scripts.json")),
    ("pages/debug.json", include_str!("pages/debug.json")),
];

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::new("warn"))
        .try_init();

    let layout = AppLayout::parse_with_sources(include_str!("app.json"), PAGES)?;
    run_native(layout.window(), app::SettingsDemo::new(layout))?;
    Ok(())
}
