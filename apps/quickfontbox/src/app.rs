//! QuickFontBox demo 后端：状态、事件和动态 data；页面在 `app.json`。
//!
//! 页面上放两个 QuickFontBox：打开一个后点另一个，当前辅助窗口会退休并转移到新按钮，
//! 内容重置为新按钮自己的字体选择（资产窃取语义）。

use std::cell::RefCell;
use std::rc::Rc;

use cloud_ui::{AppEvent, AppLayout, Application, Context, Theme, View};
use cloud_ui_render::Document;
use serde::Serialize;

use crate::quickfontbox::QuickFontBox;

/// `app.json` 的数据绑定字段。
#[derive(Serialize)]
struct AppData {
    summary: String,
    summary2: String,
}

pub(crate) struct App {
    layout: AppLayout,
    font_boxes: [Rc<RefCell<QuickFontBox>>; 2],
    pointer: Option<(f32, f32)>,
}

impl App {
    pub(crate) fn new(mut layout: AppLayout) -> Self {
        let first = Rc::new(RefCell::new(QuickFontBox::new("quick-font-box")));
        let second = Rc::new(RefCell::new(QuickFontBox::new("quick-font-box-2")));
        // 第二个字体框用不同的字号 / 字型，方便看资产窃取后内容按新按钮重置。
        let mut selection = second.borrow().selection();
        selection.size = 20;
        selection.bold = true;
        selection.italic = false;
        second.borrow_mut().set_selection(selection);

        let first_view = Rc::clone(&first);
        layout.register_custom("quick-font-box", move |view, theme, _data, name| {
            first_view.borrow().view(view, theme, name)
        });
        let second_view = Rc::clone(&second);
        layout.register_custom("quick-font-box-2", move |view, theme, _data, name| {
            second_view.borrow().view(view, theme, name)
        });

        Self {
            layout,
            font_boxes: [first, second],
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

    fn on_quick_font_box(&mut self, ctx: &mut Context, event: &AppEvent) {
        for font_box in &self.font_boxes {
            font_box.borrow_mut().handle(ctx, event);
        }
    }

    fn on_window_moved(&mut self, ctx: &mut Context, event: &AppEvent) {
        if matches!(event, AppEvent::Moved | AppEvent::Resized { .. }) {
            for font_box in &self.font_boxes {
                font_box.borrow().reposition(ctx);
            }
        }
    }

    fn on_escape(&mut self, ctx: &mut Context, event: &AppEvent) {
        if let AppEvent::Key { vk, pressed: true } | AppEvent::TextKey { vk, .. } = event
            && *vk == 0x1B
        {
            if self
                .font_boxes
                .iter()
                .any(|font_box| font_box.borrow().is_expanded())
            {
                for font_box in &self.font_boxes {
                    font_box.borrow_mut().close();
                }
            } else {
                ctx.close();
            }
        }
    }
}

impl Application for App {
    fn update(&mut self, ctx: &mut Context) {
        let _ = self.layout.update(ctx);
        for font_box in &self.font_boxes {
            font_box.borrow_mut().sync(ctx);
        }
        let events = ctx.events().to_vec();
        for event in &events {
            self.on_pointer(event);
            self.on_quick_font_box(ctx, event);
            self.on_window_moved(ctx, event);
            self.on_escape(ctx, event);
        }
    }

    fn view(&mut self, ctx: &Context) -> Document {
        let (width, height) = ctx.size();
        let theme = Theme::light();
        let summary = format!("当前：{}", self.font_boxes[0].borrow().summary());
        let summary2 = format!("当前：{}", self.font_boxes[1].borrow().summary());
        let data = serde_json::to_value(AppData { summary, summary2 })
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
            summary2: "当前：字体, 15,N".to_owned(),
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
