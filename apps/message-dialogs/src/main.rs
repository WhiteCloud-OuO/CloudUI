//! MessageDialog 内置图标预览。
//!
//! 前端：`src/app.json`（窗口属性与 4 个按钮）；后端：本文件只负责打开对话框与记录结果。
//! 运行：`cargo run --release -p message-dialogs`

#![windows_subsystem = "windows"]

use cloud_ui::{
    AppEvent, AppLayout, Application, Context, LayoutEvent, MessageDialog, Theme, View, run_native,
};
use cloud_ui_render::Document;
use serde_json::json;

struct MessageDialogs {
    layout: AppLayout,
    pointer: Option<(f32, f32)>,
    message: String,
}

impl MessageDialogs {
    fn open(&mut self, icon: &str) -> u8 {
        let mut dialog = MessageDialog::new(
            format!("MessageDialog：{icon}"),
            "这是一段用于检查图标、留白与正文换行的示例文本。\n\n图标应与左侧内容垂直居中，按钮固定在右下角。",
            icon,
            &["确定", "取消"],
        );
        dialog.style.text_size = Some(12.0);
        let result = dialog.show();
        self.message = format!(
            "{icon}：点了「{}」",
            if result == 0 { "确定" } else { "取消" }
        );
        result
    }

    fn activate(&mut self, name: &str) {
        match name {
            "failure" | "success" | "query" | "warning" => {
                self.open(name);
            }
            "all" => {
                for icon in ["failure", "success", "query", "warning"] {
                    self.open(icon);
                }
            }
            _ => {}
        }
    }
}

impl Application for MessageDialogs {
    fn update(&mut self, ctx: &mut Context) {
        let layout_events = self.layout.update(ctx);
        for event in ctx.events() {
            match event {
                AppEvent::MouseMoved { x, y } => self.pointer = Some((*x, *y)),
                AppEvent::MouseLeft => self.pointer = None,
                AppEvent::RegionClicked(name) => self.activate(name),
                AppEvent::Key {
                    vk: 0x1B,
                    pressed: true,
                } if !self.layout.popup_open() => ctx.close(),
                _ => {}
            }
        }
        for event in layout_events {
            if let LayoutEvent::ControlActivated { name } = event {
                self.activate(&name);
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
        let data = json!({ "message": self.message });
        self.layout
            .build(&mut view, &theme, &data, ctx.is_maximized());
        view.build_with_shaper(ctx)
    }
}

fn main() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/src/app.json");
    let layout = match AppLayout::load(path) {
        Ok(layout) => layout,
        Err(error) => {
            eprintln!("读布局文件失败：{error}");
            return;
        }
    };
    let options = layout.window();
    if let Err(error) = run_native(
        options,
        MessageDialogs {
            layout,
            pointer: None,
            message: "尚未打开对话框".to_owned(),
        },
    ) {
        eprintln!("message-dialogs 启动失败：{error}");
    }
}
