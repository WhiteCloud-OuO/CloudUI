//! hint 原型壳：布局在 `app.json`，这里只注册自绘控件与 Esc 关闭。

use cloud_ui::{AppEvent, AppLayout, Application, Context, Theme, View};
use cloud_ui_render::Document;

use crate::hint;

pub(crate) struct App {
    layout: AppLayout,
}

impl App {
    pub(crate) fn new(mut layout: AppLayout) -> Self {
        layout.register_custom("hint", |view, theme, _data, name| {
            hint::build(view, theme, name)
        });
        layout.register_custom("hint-zoom", |view, theme, _data, name| {
            hint::build(view, theme, name)
        });
        Self { layout }
    }
}

impl Application for App {
    fn update(&mut self, ctx: &mut Context) {
        if ctx
            .events()
            .iter()
            .any(|event| matches!(event, AppEvent::Key { vk, pressed: true } if *vk == 0x1B))
        {
            ctx.close();
            return;
        }
        let _ = self.layout.update(ctx);
    }

    fn view(&mut self, ctx: &Context) -> Document {
        let theme = Theme::light();
        let (width, height) = ctx.size();
        let mut view = View::new(width, height);
        view.set_dpi(ctx.dpi());
        self.layout.build(
            &mut view,
            &theme,
            &serde_json::json!({}),
            ctx.is_maximized(),
        );
        view.build_with_shaper(ctx)
    }
}
