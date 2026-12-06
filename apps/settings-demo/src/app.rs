//! 设置壳：布局在 `app.json`，这里只维护当前页面、页面高度和 Esc 关闭。

use cloud_ui::{
    AppEvent, AppLayout, Application, Context, LayoutEvent, MessageDialog, Theme, View,
};
use cloud_ui_render::Document;

/// 与 `app.json` 的 8 个可滚动页面、按钮滑轨项目数一致。
const PAGE_COUNT: usize = 8;

/// 页面布局的固定占高（点）：与 `app.json` 里的 page padding / 导航高度 / 列间距保持一致。
const PAGE_PADDING: f32 = 16.0;
const RAIL_HEIGHT: f32 = 44.0;
const COLUMN_GAP: f32 = 12.0;

pub(crate) struct SettingsDemo {
    layout: AppLayout,
    page: usize,
    pointer: Option<(f32, f32)>,
    translate_enabled: bool,
    translate_need_times: i64,
    translate_notice: String,
}

impl SettingsDemo {
    pub(crate) fn new(layout: AppLayout) -> Self {
        Self {
            layout,
            page: 0,
            pointer: None,
            translate_enabled: true,
            translate_need_times: 3,
            translate_notice: String::new(),
        }
    }

    fn data(&self, page_height: f32) -> serde_json::Value {
        let mut visible = [false; PAGE_COUNT];
        visible[self.page.min(PAGE_COUNT - 1)] = true;
        serde_json::json!({
            "page_visible": visible,
            "page_height": page_height,
            "translate_enabled": self.translate_enabled,
            "translate_need_times": self.translate_need_times,
            "translate_need_times_text": self.translate_need_times.to_string(),
            "translate_notice": self.translate_notice,
        })
    }
}

impl Application for SettingsDemo {
    fn update(&mut self, ctx: &mut Context) {
        for event in ctx.events() {
            match event {
                AppEvent::Key { vk, pressed: true } if *vk == 0x1B => {
                    ctx.close();
                    return;
                }
                AppEvent::MouseMoved { x, y } => self.pointer = Some((*x, *y)),
                AppEvent::MouseLeft => self.pointer = None,
                AppEvent::SwitchChanged { name, value } if name == "translate-enabled" => {
                    self.translate_enabled = *value;
                }
                AppEvent::SlideRailChanged { name, value } if name == "translate-need-times" => {
                    self.translate_need_times = (*value).clamp(3, 10);
                }
                AppEvent::RegionClicked(name) if name == "translate-reset" => {
                    let answer = MessageDialog::new(
                        "重置学习内容",
                        "确定要清空这份词典里记过的所有词条吗？上屏次数会回到 0，并重新按「没学会」上色。",
                        "warning",
                        &["取消", "重置"],
                    )
                    .show();
                    self.translate_notice = if answer == 1 {
                        "已重置学习内容（演示）".to_owned()
                    } else {
                        "已取消重置".to_owned()
                    };
                }
                _ => {}
            }
        }
        for event in self.layout.update(ctx) {
            if let LayoutEvent::ButtonSlideRailSelectedIndexChanged {
                name,
                selected_index,
            } = event
                && name == "settings-nav"
            {
                self.page = usize::from(selected_index).min(PAGE_COUNT - 1);
            }
        }
    }

    fn view(&mut self, ctx: &Context) -> Document {
        let theme = Theme::light();
        let (width, height) = ctx.size();
        // 页面高度 = 客户区 − 标题栏 − 页面上下 padding − 导航高度 − 导航与页面的间距。
        let page_height =
            (height - theme.title_bar().height - PAGE_PADDING * 2.0 - RAIL_HEIGHT - COLUMN_GAP)
                .max(120.0);
        let data = self.data(page_height);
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
