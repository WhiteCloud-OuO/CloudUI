//! hint-box 原型壳：布局在 `app.json`，这里注册自绘控件并驱动 `hint box` 的悬停状态。

use cloud_ui::{AppEvent, AppLayout, Application, Context, Theme, View};
use cloud_ui_render::Document;

use crate::hint;
use crate::hint_box::HintBox;

/// `hint` 的边长（物理像素）。
const HINT_PIXELS: f32 = 17.0;

/// 放大预览的边长（物理像素）。
const ZOOM_PIXELS: f32 = 68.0;

pub(crate) struct App {
    layout: AppLayout,
    hint_box: HintBox,
}

impl App {
    pub(crate) fn new(mut layout: AppLayout) -> Self {
        layout.register_custom("hint", |view, theme, _data, name| {
            hint::build(view, theme, name)
        });
        layout.register_custom("hint-zoom", |view, theme, _data, name| {
            hint::build(view, theme, name)
        });
        Self {
            layout,
            hint_box: HintBox::new(),
        }
    }
}

impl Application for App {
    fn update(&mut self, ctx: &mut Context) {
        for event in ctx.events() {
            if matches!(event, AppEvent::Key { vk, pressed: true } if *vk == 0x1B) {
                ctx.close();
                return;
            }
            self.hint_box.handle(event);
        }
        let _ = self.layout.update(ctx);
        self.hint_box.update(ctx);
    }

    fn view(&mut self, ctx: &Context) -> Document {
        let theme = Theme::default();
        let (width, height) = ctx.size();
        // JSON 的尺寸单位是点；按 DPI 换算，保证控件在屏幕上正好是 17 / 68 物理像素。
        let scale = ctx.dpi() as f32 / 96.0;
        let data = serde_json::json!({
            "hint_size": HINT_PIXELS / scale,
            "hint_zoom_size": ZOOM_PIXELS / scale,
        });
        let mut view = View::new(width, height);
        view.set_dpi(ctx.dpi());
        self.layout
            .build(&mut view, &theme, &data, ctx.is_maximized());
        let mut document = view.build_with_shaper(ctx);
        if self.hint_box.animating() {
            document.animating = true;
        }
        document
    }
}
