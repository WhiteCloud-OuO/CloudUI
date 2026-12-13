//! Phase 0 spike：在独立线程里跑 Cloud UI 应用窗口宿主。
//!
//! 用途：验证脚本窗口迁到 `cloud-ui` AppLayout 宿主时，窗口标题栏、自绘文本编辑、
//! 列表和 IME 是否能脱离 Server 主 UI 线程正常工作。
//!
//! 运行：`cargo run -p cloud-ui --example script_host_spike`
//! 打开后：标题栏按钮、单行编辑框、列表、关闭按钮都可以试；Esc 关闭。

use std::path::PathBuf;

use cloud_ui::{AppEvent, AppLayout, Application, Context, LayoutEvent, Theme, View, run_native};
use cloud_ui_render::Document;
use serde_json::json;

struct ScriptHostSpike {
    layout: AppLayout,
    pointer: Option<(f32, f32)>,
    status: String,
}

impl ScriptHostSpike {
    fn status(&mut self, text: impl Into<String>) {
        self.status = text.into();
    }
}

impl Application for ScriptHostSpike {
    fn update(&mut self, ctx: &mut Context) {
        let layout_events = self.layout.update(ctx);
        for event in ctx.events() {
            match event {
                AppEvent::MouseMoved { x, y } => self.pointer = Some((*x, *y)),
                AppEvent::MouseLeft => self.pointer = None,
                AppEvent::Key {
                    vk: 0x1B,
                    pressed: true,
                } if !self.layout.popup_open() => ctx.close(),
                _ => {}
            }
        }
        for event in layout_events {
            match event {
                LayoutEvent::TextChanged { name, text } => {
                    self.status(format!("文本变化：{name} = {text:?}"));
                }
                LayoutEvent::TextFocusChanged { name, focused } => {
                    self.status(format!(
                        "文本焦点：{name} {}",
                        if focused { "获得" } else { "失去" }
                    ));
                }
                LayoutEvent::TextPreedit { name, text } => {
                    self.status(format!("输入法组合：{name} = {text:?}"));
                }
                LayoutEvent::ListSelected { name, index } => {
                    self.status(format!("列表选中：{name} 第 {} 行", index + 1));
                }
                LayoutEvent::ButtonClicked { name } if name == "close" => ctx.close(),
                LayoutEvent::ButtonClicked { name } => {
                    self.status(format!("按钮：{name}"));
                }
                _ => tracing::debug!(?event, "脚本宿主 spike 布局事件"),
            }
        }
    }

    fn view(&mut self, ctx: &Context) -> Document {
        let theme = Theme::default();
        let (width, height) = ctx.size();
        let mut view = View::new(width, height);
        if let Some((x, y)) = self.pointer {
            view.pointer(x, y);
        }
        let data = json!({ "status": self.status });
        self.layout
            .build(&mut view, &theme, &data, ctx.is_maximized());
        view.build_with_shaper(ctx)
    }
}

fn layout_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/script-host-spike.json")
}

fn main() {
    let path = layout_path();
    // `AppLayout` 不是 `Send`：必须在宿主线程里读文件、建布局、跑消息循环。
    let handle = std::thread::spawn(move || {
        let layout = match AppLayout::load(&path) {
            Ok(layout) => layout,
            Err(error) => {
                eprintln!("读取 {} 失败：{error}", path.display());
                return;
            }
        };
        let options = layout.window();
        if let Err(error) = run_native(
            options,
            ScriptHostSpike {
                layout,
                pointer: None,
                status: "等待输入".to_owned(),
            },
        ) {
            eprintln!("脚本宿主 spike 启动失败：{error}");
        }
    });
    if let Err(error) = handle.join() {
        eprintln!("脚本宿主 spike 线程异常退出：{error:?}");
    }
}
