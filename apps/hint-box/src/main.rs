//! hint 控件原型：页面布局在 `app.json`，图标绘制在 `hint.rs`。
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod hint;
mod hint_box;
mod hint_popup;

use cloud_ui::{AppLayout, run_native};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::new("warn"))
        .try_init();

    let layout = AppLayout::parse(include_str!("app.json"))?;
    run_native(layout.window(), app::App::new(layout))?;
    Ok(())
}
