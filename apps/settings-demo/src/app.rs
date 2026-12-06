//! 设置壳：布局在 `app.json`，这里只维护当前页面和 Esc 关闭。

use cloud_ui::{AppEvent, AppLayout, Application, Context, LayoutEvent, Theme, View};
use cloud_ui_render::Document;

const PAGES: [(&str, &str); 8] = [
    ("输入", "输入方案、模糊音、符号映射、成对补全与双键方案。"),
    ("候选", "候选窗排布、字体、序号样式、程序名单与本地模型。"),
    ("词库", "内置 / 导入词库、生僻项与词库状态。"),
    ("短语", "自带短语、自定义短语表格与编辑操作。"),
    ("翻译", "翻译开关、词典与学习次数。"),
    ("主题", "主题选择、颜色槽位、导入导出与预览。"),
    ("脚本", "脚本列表、在线脚本获取与安装、全局热键。"),
    ("调试", "统计表、线程数、日志与数据目录操作。"),
];

pub(crate) struct SettingsDemo {
    layout: AppLayout,
    page: usize,
    pointer: Option<(f32, f32)>,
}

impl SettingsDemo {
    pub(crate) fn new(layout: AppLayout) -> Self {
        Self {
            layout,
            page: 0,
            pointer: None,
        }
    }

    fn data(&self) -> serde_json::Value {
        let (title, description) = PAGES[self.page.min(PAGES.len() - 1)];
        let selected_index = self
            .layout
            .button_slide_rail_selected_index("settings-nav")
            .unwrap_or(0);
        let selected_item = self
            .layout
            .button_slide_rail_selected_item("settings-nav")
            .unwrap_or_default();
        serde_json::json!({
            "page_title": title,
            "page_desc": description,
            "selected_index": selected_index,
            "selected_item": selected_item,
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
                self.page = usize::from(selected_index).min(PAGES.len() - 1);
            }
        }
    }

    fn view(&mut self, ctx: &Context) -> Document {
        let theme = Theme::light();
        let data = self.data();
        let (width, height) = ctx.size();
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
