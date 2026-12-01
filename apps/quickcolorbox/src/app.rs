//! QuickColorBox demo 后端：状态、事件和动态 data；页面在 `app.json`。

use std::cell::RefCell;
use std::rc::Rc;

use cloud_ui::{AppEvent, AppLayout, Application, Context, Theme, View};
use cloud_ui_render::Document;
use serde::Serialize;

use crate::quickcolorbox::QuickColorBox;

/// `app.json` 的数据绑定字段。
#[derive(Serialize)]
struct AppData {
    summary: String,
    use_opacity: bool,
}

pub(crate) struct App {
    layout: AppLayout,
    color_box: Rc<RefCell<QuickColorBox>>,
    pointer: Option<(f32, f32)>,
}

impl App {
    pub(crate) fn new(mut layout: AppLayout) -> Self {
        let color_box = Rc::new(RefCell::new(QuickColorBox::new("quick-color-box")));
        let view_box = Rc::clone(&color_box);
        layout.register_custom("quick-color-box", move |view, theme, _data, name| {
            view_box.borrow().view(view, theme, name)
        });
        Self {
            layout,
            color_box,
            pointer: None,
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
            self.color_box.borrow_mut().set_use_opacity(*value);
        }
    }

    fn on_color_box(&mut self, ctx: &mut Context, event: &AppEvent) {
        self.color_box.borrow_mut().handle(ctx, event);
    }

    fn on_window_moved(&mut self, ctx: &mut Context, event: &AppEvent) {
        if matches!(event, AppEvent::Moved | AppEvent::Resized { .. }) {
            self.color_box.borrow().reposition(ctx);
        }
    }

    fn on_escape(&mut self, ctx: &mut Context, event: &AppEvent, popup_was_open: bool) {
        if let AppEvent::Key { vk, pressed: true } | AppEvent::TextKey { vk, .. } = event
            && *vk == 0x1B
        {
            if popup_was_open {
                self.color_box.borrow_mut().close();
            } else {
                ctx.close();
            }
        }
    }
}

impl Application for App {
    fn update(&mut self, ctx: &mut Context) {
        let popup_was_open = self.color_box.borrow().is_expanded();
        let _ = self.layout.update(ctx);
        self.color_box.borrow_mut().sync(ctx);
        let events = ctx.events().to_vec();
        for event in &events {
            self.on_pointer(event);
            self.on_use_opacity(event);
            self.on_color_box(ctx, event);
            self.on_window_moved(ctx, event);
            self.on_escape(ctx, event, popup_was_open);
        }
    }

    fn view(&mut self, ctx: &Context) -> Document {
        let (width, height) = ctx.size();
        let theme = Theme::light();
        let summary = format!("当前：{}", self.color_box.borrow().summary());
        let use_opacity = self.color_box.borrow().use_opacity();
        let data = serde_json::to_value(AppData {
            summary,
            use_opacity,
        })
        .expect("序列化 QuickColorBox 数据失败");

        let mut view = View::new(width, height);
        view.set_dpi(ctx.dpi());
        if let Some((x, y)) = self.pointer {
            view.pointer(x, y);
        }
        self.layout
            .build(&mut view, &theme, &data, ctx.is_maximized());
        view.build(|text, slot, size| ctx.measure_text(text, slot, size))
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
            use_opacity: false,
        })
        .expect("data");
        app.layout
            .validate_data(&data)
            .expect("app.json 绑定应与 AppData 对齐");
        let mut view = View::new(760.0, 520.0);
        app.layout.build(&mut view, &Theme::dark(), &data, false);
        let _ =
            view.build(|text, _slot, size| (text.chars().count() as f32 * size * 0.6, size * 1.25));
    }
}
