//! QuickColorBox 复合控件 demo：主页面布局与 `color_box` 节点在 `app.json`。

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;

use cloud_ui::{AppLayout, run_native};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::new("warn"))
        .try_init();

    let layout = AppLayout::parse(include_str!("app.json"))?;
    let mut options = layout.window();
    options.minimum_width = Some(560.0);
    options.minimum_height = Some(400.0);
    run_native(options, app::App::new(layout))?;
    Ok(())
}
