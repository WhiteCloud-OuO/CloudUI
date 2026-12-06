//! 设置壳：左侧 `button_slide_rail` 导航，右侧当前页占位。

use cloud_ui::{
    Align, AppEvent, Application, Axis, Context, Edges, Justify, PanelStyle, StackStyle,
    TextBlockStyle, Theme, TitleBarButtons, View,
};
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
    page: usize,
}

impl SettingsDemo {
    pub(crate) fn new() -> Self {
        Self { page: 0 }
    }
}

impl Application for SettingsDemo {
    fn update(&mut self, ctx: &mut Context) {
        for event in ctx.events() {
            match event {
                AppEvent::ButtonSlideRailChanged { name, index } if name == "settings-nav" => {
                    self.page = (*index).min(PAGES.len() - 1);
                }
                AppEvent::Key { vk, pressed: true } if *vk == 0x1B => ctx.close(),
                _ => {}
            }
        }
    }

    fn view(&mut self, ctx: &Context) -> Document {
        let theme = Theme::light();
        let (width, height) = ctx.size();
        let mut view = View::new(width, height);
        view.set_dpi(ctx.dpi());
        view.background_rounded(theme.background, 12.0);
        view.title_bar(
            "CloudIME 设置 · Cloud UI 原型",
            theme.title_bar(),
            ctx.is_maximized(),
            TitleBarButtons::default(),
        );

        let body = view.flex(
            Axis::Row,
            false,
            Justify::Start,
            Align::Stretch,
            StackStyle::padded(0.0, 0.0),
            |ui| {
                let sidebar = ui.panel(
                    PanelStyle {
                        background: theme.surface_alt,
                        radius: 0.0,
                        padding: Edges {
                            top: 18.0,
                            right: 14.0,
                            bottom: 14.0,
                            left: 14.0,
                        },
                    },
                    |ui| {
                        ui.label("设置", theme.title());
                        ui.spacer(0.0, 10.0);
                        let mut rail = theme.button_slide_rail();
                        rail.list = PAGES.iter().map(|(name, _)| (*name).to_owned()).collect();
                        rail.selected = self.page;
                        rail.width = 196.0;
                        rail.item_size = 40.0;
                        ui.button_slide_rail("settings-nav", rail);
                        ui.spacer(0.0, 10.0);
                        ui.text_block(
                            "button_slide_rail 原型：单击文本项目切换页面。",
                            TextBlockStyle {
                                size: theme.muted_size,
                                color: theme.muted,
                                auto_text_wrapping: true,
                                ..TextBlockStyle::default()
                            },
                        );
                        ui.flex_spacer();
                        ui.label("Cloud UI · settings-demo", theme.muted());
                    },
                );
                ui.set_width(sidebar, 240.0);

                let content = ui.panel(
                    PanelStyle {
                        background: theme.background,
                        radius: 0.0,
                        padding: Edges::all(28.0),
                    },
                    |ui| {
                        let (title, description) = PAGES[self.page];
                        ui.label(title, theme.title());
                        ui.spacer(0.0, 6.0);
                        ui.label(
                            format!("当前选中：{title}（索引 {}）", self.page),
                            theme.muted(),
                        );
                        ui.spacer(0.0, 18.0);
                        ui.text_block(
                            description,
                            TextBlockStyle {
                                size: theme.font_size,
                                color: theme.text,
                                auto_text_wrapping: true,
                                ..TextBlockStyle::default()
                            },
                        );
                        ui.spacer(0.0, 18.0);
                        ui.panel(
                            PanelStyle {
                                background: theme.surface,
                                radius: theme.radius,
                                padding: Edges::all(16.0),
                            },
                            |ui| {
                                ui.label("页面内容待迁移", theme.label());
                                ui.spacer(0.0, 6.0);
                                ui.text_block(
                                    "词库、翻译、调试、短语、候选、输入、主题、脚本页面的表单与状态会在后续阶段逐步接入。",
                                    TextBlockStyle {
                                        size: theme.font_size,
                                        color: theme.muted,
                                        auto_text_wrapping: true,
                                        ..TextBlockStyle::default()
                                    },
                                );
                            },
                        );
                    },
                );
                ui.set_grow(content, 1.0);
            },
        );
        view.set_grow(body, 1.0);
        view.build_with_shaper(ctx)
    }
}
