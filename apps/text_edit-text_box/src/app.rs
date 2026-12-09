//! `text_edit` / `text_box` 真机测试界面：布局在 `app.json`，这里只维护状态栏与 Esc。

use cloud_ui::{AppEvent, AppLayout, Application, Context, LayoutEvent, Theme, View};
use cloud_ui_render::Document;
use serde::Serialize;

#[derive(Serialize)]
struct AppData {
    status: String,
}

pub(crate) struct App {
    layout: AppLayout,
    status: String,
}

impl App {
    pub(crate) fn new(layout: AppLayout) -> Self {
        Self {
            layout,
            status: "就绪：点击编辑框开始测试；Esc 关闭".to_owned(),
        }
    }
}

impl Application for App {
    fn update(&mut self, ctx: &mut Context) {
        for event in self.layout.update(ctx) {
            self.status = match event {
                LayoutEvent::TextChanged { name, text } => {
                    format!("TextChanged {name}: {}", short(&text))
                }
                LayoutEvent::TextFocusChanged { name, focused } => {
                    format!("TextFocusChanged {name}: focused={focused}")
                }
                LayoutEvent::TextPreedit { name, text } => {
                    format!("TextPreedit {name}: {}", short(&text))
                }
                _ => continue,
            };
        }
        for event in ctx.events() {
            if matches!(
                event,
                AppEvent::Key {
                    vk: 0x1B,
                    pressed: true
                }
            ) {
                ctx.close();
            }
        }
    }

    fn view(&mut self, ctx: &Context) -> Document {
        let (width, height) = ctx.size();
        let theme = Theme::default();
        let data = serde_json::to_value(AppData {
            status: self.status.clone(),
        })
        .expect("序列化测试状态失败");
        let mut view = View::new(width, height);
        view.set_dpi(ctx.dpi());
        self.layout
            .build(&mut view, &theme, &data, ctx.is_maximized());
        view.build_with_shaper(ctx)
    }
}

fn short(text: &str) -> String {
    let mut out: String = text.chars().take(72).collect();
    if text.chars().count() > 72 {
        out.push('…');
    }
    out.replace('\n', "\\n")
}
