//! CloudIME 设置页迁移到 Cloud UI 的框架 demo。
//!
//! 当前只搭壳：无边框窗口 + 自绘标题栏 + 顶部 `button_slide_rail` 导航 + 8 个子页面。
//! 每个设置页是 `pages/` 下的独立 JSON，由 `scrollable_page.subpage` 绑定。

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
// 设置页的 data 是一棵很大的 json! 对象，默认递归上限不够。
#![recursion_limit = "512"]

mod app;

use cloud_ui::{AppLayout, WindowIcon, run_native};

/// 窗口位置记忆文件；模拟真实设置程序把位置放到 `%LOCALAPPDATA%`。
fn position_path() -> std::path::PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    base.join("CloudUI").join("settings-demo-window.json")
}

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
    let mut options = layout.window();
    options.remember_position = Some(position_path());
    // 暂时直接用 CloudIME 图标；以后设置程序改成自己的资源 ID 或外部 .ico。
    options.icon = Some(WindowIcon::Bytes(include_bytes!("cloudime.ico").to_vec()));
    run_native(options, app::SettingsDemo::new(layout))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use cloud_ui::AppLayout;

    /// JSON 能加载、演示 data 覆盖全部绑定；改页面时这条先炸，比开窗口才发现快。
    #[test]
    fn layout_and_demo_data_validate() {
        let layout = AppLayout::parse_with_sources(include_str!("app.json"), super::PAGES)
            .expect("布局应能加载");
        let demo = super::app::SettingsDemo::new(layout);
        let data = demo.data(600.0);
        demo.layout()
            .validate_data(&data)
            .unwrap_or_else(|errors| panic!("{errors:#?}"));
    }
}
