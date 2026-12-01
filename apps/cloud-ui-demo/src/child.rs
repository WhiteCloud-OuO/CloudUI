//! 子窗口后端：状态、事件与动态数据；界面在 `child.json`。

use cloud_ui::{
    AppEvent, AppLayout, Application, CLOSE_ACTION, Context, LayoutError, Theme, View,
    WindowOptions,
};
use cloud_ui_render::Document;
use serde::Serialize;

/// `child.json` 的数据绑定字段。
#[derive(Serialize)]
struct ChildData {
    text: String,
    text_text: String,
}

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

    fn on_pointer(&mut self, _ctx: &mut Context, event: &AppEvent) {
        match event {
            AppEvent::MouseMoved { x, y } => self.pointer = Some((*x, *y)),
            AppEvent::MouseLeft => self.pointer = None,
            _ => {}
        }
    }

    fn on_child_text(&mut self, _ctx: &mut Context, event: &AppEvent) {
        if let AppEvent::TextChanged { name, text } = event
            && name == "child"
        {
            self.text = text.clone();
        }
    }

    fn on_escape(&mut self, ctx: &mut Context, event: &AppEvent) {
        if let AppEvent::Key { vk, pressed: true } | AppEvent::TextKey { vk, .. } = event
            && *vk == 0x1B
        {
            ctx.close();
        }
    }

    region_button!(on_close_button, CLOSE_ACTION, |_demo, ctx| {
        ctx.close();
    });
}

impl Application for Child {
    fn update(&mut self, ctx: &mut Context) {
        let _ = self.layout.update(ctx);
        let events = ctx.events().to_vec();
        for event in &events {
            route!(
                self,
                ctx,
                event;
                on_pointer,
                on_child_text,
                on_escape,
                on_close_button,
            );
        }
    }

    fn view(&mut self, ctx: &Context) -> Document {
        let (width, height) = ctx.size();
        let theme = Theme::dark();
        let data = serde_json::to_value(ChildData {
            text: self.text.clone(),
            text_text: format!("输入：{}", self.text),
        })
        .expect("序列化子窗口数据失败");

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
        let data = serde_json::to_value(ChildData {
            text: String::new(),
            text_text: "输入：".to_owned(),
        })
        .expect("序列化子窗口数据失败");
        child
            .layout
            .validate_data(&data)
            .expect("child.json 绑定应与 ChildData 对齐");
        let mut view = View::new(440.0, 300.0);
        child.layout.build(&mut view, &theme, &data, false);
        let _ =
            view.build(|text, _slot, size| (text.chars().count() as f32 * size * 0.6, size * 1.25));
    }
}
