//! `window-animation` 原型：窗口出现 / 销毁时的高度过渡。
//!
//! 动画由 `cloud-ui` 的窗口壳按 `use_window_animation` / `window_animation_time` 驱动：
//! 出现时客户区高度从 1 点长到目标高度，关闭前缩回 1 点再销毁。
//! 应用只负责画内容；这里把每帧拿到的客户区高度显示出来，方便对比动画进度。

use cloud_ui::{AppEvent, AppLayout, Application, Context, Theme, View};
use cloud_ui_render::Document;

pub(crate) struct App {
    layout: AppLayout,
}

impl App {
    pub(crate) fn new(layout: AppLayout) -> Self {
        Self { layout }
    }
}

impl Application for App {
    fn update(&mut self, ctx: &mut Context) {
        for event in ctx.events() {
            match event {
                AppEvent::Key { vk, pressed: true } if *vk == 0x1B => {
                    ctx.close();
                    return;
                }
                AppEvent::RegionClicked(name) if name == "anim-close" => {
                    ctx.close();
                    return;
                }
                _ => {}
            }
        }
    }

    fn view(&mut self, ctx: &Context) -> Document {
        let theme = Theme::default();
        let (width, height) = ctx.size();
        let data = serde_json::json!({
            "height_text": format!("{height:.0} 点"),
            "width_text": format!("{width:.0} 点"),
        });
        let mut view = View::new(width, height);
        view.set_dpi(ctx.dpi());
        self.layout.build(&mut view, &theme, &data, false);
        view.build_with_shaper(ctx)
    }
}
