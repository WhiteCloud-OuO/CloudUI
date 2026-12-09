//! QuickColorBox demo 后端：状态、事件和动态 data；页面在 `app.json`。
//!
//! 两个颜色框现在是 `cloud-ui` 的 JSON `color_box` 节点；辅助窗口、状态和事件由
//! `AppLayout` 管理。应用只维护 `use_opacity` 和每帧的摘要文本。

use cloud_ui::{AppEvent, AppLayout, Application, Context, Theme, View};
use cloud_ui_render::Document;
use serde::Serialize;

/// `app.json` 的数据绑定字段。
#[derive(Serialize)]
struct AppData {
    summary: String,
    summary2: String,
    use_opacity: bool,
}

pub(crate) struct App {
    layout: AppLayout,
    pointer: Option<(f32, f32)>,
    use_opacity: bool,
}

impl App {
    pub(crate) fn new(layout: AppLayout) -> Self {
        Self {
            layout,
            pointer: None,
            use_opacity: false,
        }
    }

    fn on_pointer(&mut self, event: &AppEvent) {
        match event {
            AppEvent::MouseMoved { x, y } => self.pointer = Some((*x, *y)),
            AppEvent::MouseLeft => self.pointer = None,
            _ => {}
        }
    }

    fn on_use_opacity(&mut self, event: &AppEvent) {
        if let AppEvent::CheckBoxChanged { name, value } = event
            && name == "use-opacity"
        {
            self.use_opacity = *value;
        }
    }

    fn on_escape(&mut self, ctx: &mut Context, event: &AppEvent, popup_was_open: bool) {
        if let AppEvent::Key { vk, pressed: true } = event
            && *vk == 0x1B
        {
            if popup_was_open {
                self.layout.close_popups();
            } else {
                ctx.close();
            }
        }
    }
}

impl Application for App {
    fn update(&mut self, ctx: &mut Context) {
        let popup_was_open = self.layout.popup_open();
        let _ = self.layout.update(ctx);
        let events = ctx.events().to_vec();
        for event in &events {
            self.on_pointer(event);
            self.on_use_opacity(event);
            self.on_escape(ctx, event, popup_was_open);
        }
    }

    fn view(&mut self, ctx: &Context) -> Document {
        let (width, height) = ctx.size();
        let theme = Theme::default();
        let summary = format!(
            "当前：{}",
            self.layout
                .color_box_color("quick-color-box")
                .map_or_else(|| "—".to_owned(), |color| color.hex(self.use_opacity))
        );
        let summary2 = format!(
            "当前：{}",
            self.layout
                .color_box_color("quick-color-box-2")
                .map_or_else(|| "—".to_owned(), |color| color.hex(self.use_opacity))
        );
        let data = serde_json::to_value(AppData {
            summary,
            summary2,
            use_opacity: self.use_opacity,
        })
        .expect("序列化 QuickColorBox 数据失败");

        let mut view = View::new(width, height);
        view.set_dpi(ctx.dpi());
        if let Some((x, y)) = self.pointer {
            view.pointer(x, y);
        }
        self.layout
            .build(&mut view, &theme, &data, ctx.is_maximized());
        view.build_with_shaper(ctx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_layout_builds() {
        let layout = AppLayout::parse(include_str!("app.json")).expect("app.json");
        let mut app = App::new(layout);
        let data = serde_json::to_value(AppData {
            summary: "当前：#33CCFF".to_owned(),
            summary2: "当前：#E23A3A".to_owned(),
            use_opacity: false,
        })
        .expect("data");
        app.layout
            .validate_data(&data)
            .expect("app.json 绑定应与 AppData 对齐");
        let mut view = View::new(760.0, 640.0);
        app.layout.build(&mut view, &Theme::default(), &data, false);
        let _ =
            view.build(|text, _slot, size| (text.chars().count() as f32 * size * 0.6, size * 1.25));
    }
}
