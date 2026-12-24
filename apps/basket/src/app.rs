//! 篮子 demo 后端：把 `LayoutEvent::BasketFilesDropped` / `BasketWarning` 显示在底部标签上。

use cloud_ui::{AppEvent, AppLayout, Application, Context, LayoutEvent, Theme, View};
use cloud_ui_render::Document;

pub(crate) struct App {
    layout: AppLayout,
    notices: Vec<String>,
}

impl App {
    pub(crate) fn new(layout: AppLayout) -> Self {
        Self {
            layout,
            notices: vec!["拖入 txt / md 文件试试".to_owned()],
        }
    }

    fn push_notice(&mut self, notice: String) {
        self.notices.push(notice);
        if self.notices.len() > 4 {
            self.notices.remove(0);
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
        }
        let events = self.layout.update(ctx);
        for event in events {
            match event {
                LayoutEvent::BasketFilesDropped { name, files } => {
                    let names: Vec<_> = files
                        .iter()
                        .map(|file| format!("{}（{}）", file.name, file.id))
                        .collect();
                    self.push_notice(format!("{name} 收下：{}", names.join("、")));
                }
                LayoutEvent::BasketWarning {
                    name,
                    path,
                    message,
                } => {
                    self.push_notice(format!("{name} 警告：{}：{message}", path.display()));
                }
                LayoutEvent::ButtonClicked { name } if name == "clear_save" => {
                    match self.layout.basket_clear("drop", true) {
                        Ok(()) => self.push_notice("已清空并保存".to_owned()),
                        Err(error) => self.push_notice(format!("清空失败：{error}")),
                    }
                }
                LayoutEvent::ButtonClicked { name } if name == "clear_discard" => {
                    match self.layout.basket_clear("drop", false) {
                        Ok(()) => self.push_notice("已清空（不保存）".to_owned()),
                        Err(error) => self.push_notice(format!("清空失败：{error}")),
                    }
                }
                _ => {}
            }
        }
    }

    fn view(&mut self, ctx: &Context) -> Document {
        let theme = Theme::default();
        let (width, height) = ctx.size();
        let data = serde_json::json!({ "status": self.notices.join("\n") });
        let mut view = View::new(width, height);
        view.set_dpi(ctx.dpi());
        self.layout
            .build(&mut view, &theme, &data, ctx.is_maximized());
        view.build_with_shaper(ctx)
    }
}
