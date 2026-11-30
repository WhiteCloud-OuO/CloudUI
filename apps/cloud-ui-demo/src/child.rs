//! 子窗口后端：状态、事件与动态数据；界面在 `child.json`。

use cloud_ui::{
    AppEvent, AppLayout, Application, CLOSE_ACTION, Context, LayoutError, Theme, View,
    WindowOptions,
};
use cloud_ui_render::Document;
use serde_json::json;

pub(crate) struct Child {
    layout: AppLayout,
    pointer: Option<(f32, f32)>,
    text: String,
}

impl Child {
    pub(crate) fn new() -> Result<Self, LayoutError> {
        Ok(Self {
            layout: AppLayout::parse(include_str!("child.json"))?,
            pointer: None,
            text: String::new(),
        })
    }

    pub(crate) fn window_options(&self) -> WindowOptions {
        let mut options = self.layout.window();
        options.min_size = Some((360.0, 220.0));
        options
    }
}

impl Application for Child {
    fn update(&mut self, ctx: &mut Context) {
        self.layout.sync(ctx);
        for event in ctx.events() {
            self.layout.handle(ctx, event);
            match event {
                AppEvent::MouseMoved { x, y } => self.pointer = Some((*x, *y)),
                AppEvent::MouseLeft => self.pointer = None,
                AppEvent::RegionClicked(name) if name == CLOSE_ACTION => ctx.close(),
                AppEvent::TextChanged { name, text } if name == "child" => {
                    self.text = text.clone();
                }
                AppEvent::Key { vk, pressed: true } | AppEvent::TextKey { vk, .. }
                    if *vk == 0x1B =>
                {
                    ctx.close()
                }
                _ => {}
            }
        }
        let _ = self.layout.take_events();
    }

    fn view(&mut self, ctx: &Context) -> Document {
        let (width, height) = ctx.size();
        let theme = Theme::dark();
        let data = json!({
            "text": self.text.clone(),
            "text_text": format!("输入：{}", self.text),
        });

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
    fn child_layout_builds() {
        let mut child = Child::new().expect("child.json");
        let theme = Theme::dark();
        let data = json!({ "text": "", "text_text": "输入：" });
        let mut view = View::new(440.0, 300.0);
        child.layout.build(&mut view, &theme, &data, false);
        let _ =
            view.build(|text, _slot, size| (text.chars().count() as f32 * size * 0.6, size * 1.25));
    }
}
