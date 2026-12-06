//! ActivePanel demo：主页面布局在 `app.json`，两个子页面在 `settings.json` / `notes.json`。
//!
//! 子页面 `src` 相对布局文件解析；demo 用 `include_str!` 内嵌，所以走
//! [`AppLayout::parse_with_sources`]，不依赖运行目录。

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;

use cloud_ui::{AppLayout, run_native};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::new("warn"))
        .try_init();

    let layout = AppLayout::parse_with_sources(
        include_str!("app.json"),
        &[
            ("settings.json", include_str!("settings.json")),
            ("advanced.json", include_str!("advanced.json")),
            ("notes.json", include_str!("notes.json")),
            (
                "pages/options-row.json",
                include_str!("pages/options-row.json"),
            ),
        ],
    )?;
    let mut options = layout.window();
    options.minimum_width = Some(640.0);
    options.minimum_height = Some(480.0);
    run_native(
        options,
        app::App::with_snapshot(layout, Some(app::default_snapshot_path())),
    )?;
    Ok(())
}
