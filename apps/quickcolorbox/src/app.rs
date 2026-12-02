//! QuickColorBox demo 后端：状态、事件和动态 data；页面在 `app.json`。
//!
//! 页面上放两个 QuickColorBox：打开一个后点另一个，当前辅助窗口会退休并转移到新按钮，
//! 内容重置为新按钮自己的颜色（资产窃取语义）。

use std::cell::RefCell;
use std::rc::Rc;

use cloud_ui::{AppEvent, AppLayout, Application, Context, Theme, View};
use cloud_ui_render::Document;
use serde::Serialize;

use crate::quickcolorbox::{QuickColorBox, Rgba};

/// `app.json` 的数据绑定字段。
#[derive(Serialize)]
struct AppData {
    summary: String,
    summary2: String,
    use_opacity: bool,
}

pub(crate) struct App {
    layout: AppLayout,
    color_boxes: [Rc<RefCell<QuickColorBox>>; 2],
    pointer: Option<(f32, f32)>,
}

impl App {
    pub(crate) fn new(mut layout: AppLayout) -> Self {
        let first = Rc::new(RefCell::new(QuickColorBox::new("quick-color-box")));
        let second = Rc::new(RefCell::new(QuickColorBox::new("quick-color-box-2")));
        second
            .borrow_mut()
            .set_color(Rgba::new(0xE2, 0x3A, 0x3A, 0xFF));

        let first_view = Rc::clone(&first);
        layout.register_custom("quick-color-box", move |view, theme, _data, name| {
            first_view.borrow().view(view, theme, name)
        });
        let second_view = Rc::clone(&second);
        layout.register_custom("quick-color-box-2", move |view, theme, _data, name| {
            second_view.borrow().view(view, theme, name)
        });

        Self {
            layout,
            color_boxes: [first, second],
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
            for color_box in &self.color_boxes {
                color_box.borrow_mut().set_use_opacity(*value);
            }
        }
    }

    fn on_color_box(&mut self, ctx: &mut Context, event: &AppEvent) {
        for color_box in &self.color_boxes {
            color_box.borrow_mut().handle(ctx, event);
        }
    }

    fn on_window_moved(&mut self, ctx: &mut Context, event: &AppEvent) {
        if matches!(event, AppEvent::Moved | AppEvent::Resized { .. }) {
            for color_box in &self.color_boxes {
                color_box.borrow().reposition(ctx);
            }
        }
    }

    fn on_escape(&mut self, ctx: &mut Context, event: &AppEvent, popup_was_open: bool) {
        if let AppEvent::Key { vk, pressed: true } | AppEvent::TextKey { vk, .. } = event
            && *vk == 0x1B
        {
            if popup_was_open {
                for color_box in &self.color_boxes {
                    color_box.borrow_mut().close();
                }
            } else {
                ctx.close();
            }
        }
    }
}

impl Application for App {
    fn update(&mut self, ctx: &mut Context) {
        let popup_was_open = self
            .color_boxes
            .iter()
            .any(|color_box| color_box.borrow().is_expanded());
        let _ = self.layout.update(ctx);
        for color_box in &self.color_boxes {
            color_box.borrow_mut().sync(ctx);
        }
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
        let summary = format!("当前：{}", self.color_boxes[0].borrow().summary());
        let summary2 = format!("当前：{}", self.color_boxes[1].borrow().summary());
        let use_opacity = self.color_boxes[0].borrow().use_opacity();
        let data = serde_json::to_value(AppData {
            summary,
            summary2,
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
            summary2: "当前：#E23A3A".to_owned(),
            use_opacity: false,
        })
        .expect("data");
        app.layout
            .validate_data(&data)
            .expect("app.json 绑定应与 AppData 对齐");
        let mut view = View::new(760.0, 640.0);
        app.layout.build(&mut view, &Theme::dark(), &data, false);
        let _ =
            view.build(|text, _slot, size| (text.chars().count() as f32 * size * 0.6, size * 1.25));
    }
}
