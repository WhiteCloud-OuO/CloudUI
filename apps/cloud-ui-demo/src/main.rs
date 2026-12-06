//! `cloud-ui` 的最小独立窗口示例：普通 Win32 窗口、消息循环、Document 渲染。
//!
//! release 编成 GUI 子系统，避免独立应用弹控制台；debug 保留控制台看 `tracing` 警告。
//!
//! 前端布局在 `demo.json` / `p0.json` / `child.json`；本目录的 `.rs` 只保留状态、事件与
//! 动态内容。页面布局与后端逻辑文件按规则同名。

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[macro_use]
mod macros;
mod child;
mod demo;
mod list_popup;
mod p0;

use cloud_ui::{AppLayout, TrayMenuItem, TrayOptions, run_native};

/// 文本列表辅助窗口与文本列表对话框共用的数据。
pub(crate) const TEXT_LIST: [&str; 8] = [
    "张伟",
    "张伟明",
    "李娜",
    "王芳",
    "Alice",
    "alphabet",
    "欧阳娜娜",
    "这是一个特别特别长的人名用字测试文本，用来看截断省略号或底部水平滚动条",
];

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::new("warn"))
        .try_init();

    let layout = AppLayout::parse_with_sources(
        include_str!("demo.json"),
        &[("pages/demo-page.json", include_str!("pages/demo-page.json"))],
    )?;
    let mut options = layout.window();
    options.minimum_width = Some(420.0);
    options.minimum_height = Some(360.0);
    options.tray = Some(TrayOptions::new("Cloud UI Demo").menu(vec![
        TrayMenuItem::new("show", "显示窗口"),
        TrayMenuItem::new("hide", "隐藏到托盘"),
        TrayMenuItem::new("quit", "退出"),
    ]));

    run_native(options, demo::Demo::new(layout))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demo_layouts_parse() {
        let demo = AppLayout::parse_with_sources(
            include_str!("demo.json"),
            &[("pages/demo-page.json", include_str!("pages/demo-page.json"))],
        )
        .expect("demo.json");
        let _ = demo::Demo::new(demo);
        let _ = p0::P0Demo::new().expect("p0.json");
        let _ = child::Child::new().expect("child.json");
    }
}
