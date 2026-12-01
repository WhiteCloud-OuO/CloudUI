//! QuickFontBox demo 后端：状态、事件和动态 data；页面在 `app.json`。

use std::cell::RefCell;
use std::rc::Rc;

use cloud_ui::{
    AppEvent, AppLayout, Application, CLOSE_ACTION, Context, MAXIMIZE_ACTION, MINIMIZE_ACTION,
    Theme, View,
};
use cloud_ui_render::Document;
use serde::Serialize;

use crate::quickfontbox::QuickFontBox;

/// `app.json` 的数据绑定字段。
#[derive(Serialize)]
struct AppData {
    summary: String,
}

pub(crate) struct App {
    layout: AppLayout,
    font_box: Rc<RefCell<QuickFontBox>>,
    pointer: Option<(f32, f32)>,
}

impl App {
    pub(crate) fn new(mut layout: AppLayout) -> Self {
        let font_box = Rc::new(RefCell::new(QuickFontBox::new("quick-font-box")));
        let view_box = Rc::clone(&font_box);
        layout.register_custom("quick-font-box", move |view, theme, _data, name| {
            view_box.borrow().view(view, theme, name)
        });
        Self {
            layout,
            font_box,
            pointer: None,
        }
    }

    fn on_pointer(&mut self, _ctx: &mut Context, event: &AppEvent) {
        match event {
            AppEvent::MouseMoved { x, y } => self.pointer = Some((*x, *y)),
            AppEvent::MouseLeft => self.pointer = None,
            _ => {}
        }
    }

    fn on_quick_font_box(&mut self, ctx: &mut Context, event: &AppEvent) {
        self.font_box.borrow_mut().handle(ctx, event);
    }

    fn on_window_moved(&mut self, ctx: &mut Context, event: &AppEvent) {
        if matches!(event, AppEvent::Moved | AppEvent::Resized { .. }) {
            self.font_box.borrow().reposition(ctx);
        }
    }

    fn on_minimize_button(&mut self, ctx: &mut Context, event: &AppEvent) {
        if let AppEvent::RegionClicked(name) = event
            && name == MINIMIZE_ACTION
        {
            ctx.minimize();
        }
    }

    fn on_maximize_button(&mut self, ctx: &mut Context, event: &AppEvent) {
        if let AppEvent::RegionClicked(name) = event
            && name == MAXIMIZE_ACTION
        {
            ctx.toggle_maximize();
        }
    }

    fn on_close_button(&mut self, ctx: &mut Context, event: &AppEvent) {
        if let AppEvent::RegionClicked(name) = event
            && name == CLOSE_ACTION
        {
            ctx.close();
        }
    }

    fn on_escape(&mut self, ctx: &mut Context, event: &AppEvent) {
        if let AppEvent::Key { vk, pressed: true } | AppEvent::TextKey { vk, .. } = event
            && *vk == 0x1B
        {
            if self.font_box.borrow().is_expanded() {
                self.font_box.borrow_mut().close();
            } else {
                ctx.close();
            }
        }
    }
}

impl Application for App {
    fn update(&mut self, ctx: &mut Context) {
        let _ = self.layout.update(ctx);
        self.font_box.borrow_mut().sync(ctx);
        let events = ctx.events().to_vec();
        for event in &events {
            self.on_pointer(ctx, event);
            self.on_quick_font_box(ctx, event);
            self.on_window_moved(ctx, event);
            self.on_minimize_button(ctx, event);
            self.on_maximize_button(ctx, event);
            self.on_close_button(ctx, event);
            self.on_escape(ctx, event);
        }
    }

    fn view(&mut self, ctx: &Context) -> Document {
        let (width, height) = ctx.size();
        let theme = Theme::light();
        let data = serde_json::to_value(AppData {
            summary: format!("当前：{}", self.font_box.borrow().summary()),
        })
        .expect("序列化 QuickFontBox 数据失败");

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
            summary: "当前：字体, 15,N".to_owned(),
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
