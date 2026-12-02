//! ActivePanel demo 后端：转发拖动 / 缩放 / 收缩事件与子页面控件事件，页面在 JSON 里。

use cloud_ui::{AppEvent, AppLayout, Application, Context, LayoutEvent, Theme, View};
use cloud_ui_render::Document;
use serde::Serialize;

/// `app.json` 里的面板名与主页面按钮名。
const SETTINGS: &str = "settings";
const NOTES: &str = "notes";
const TOGGLE: &str = "toggle";
const RESET: &str = "reset";
const SHOW: &str = "show";
/// 子页面里的控件名（事件里带 `settings/` 前缀）。
const NOTE_EDIT: &str = "settings/note";
const APPLY: &str = "settings/apply";
const ADVANCED_APPLY: &str = "settings/advanced/apply";

/// `app.json` / 子页面的数据绑定字段。
#[derive(Serialize)]
struct AppData {
    status: String,
    toggle_text: String,
    note: String,
    panel_title: String,
}

pub(crate) struct App {
    layout: AppLayout,
    pointer: Option<(f32, f32)>,
    /// 最近一次面板 / 子页面事件，显示在主页面标签里。
    status: String,
    /// 子页面编辑框的内容，回填进共享 data。
    note: String,
}

impl App {
    pub(crate) fn new(layout: AppLayout) -> Self {
        Self {
            layout,
            pointer: None,
            status: "尚无事件".to_owned(),
            note: "子页面与主页面共享同一份 data".to_owned(),
        }
    }

    fn on_layout_event(&mut self, event: &LayoutEvent) {
        match event {
            LayoutEvent::ActivePanelChanged {
                name,
                x,
                y,
                width,
                height,
                collapsed,
            } => {
                let state = if *collapsed { "胶囊" } else { "展开" };
                self.status =
                    format!("{name} {state}：位置 ({x:.0}, {y:.0})，尺寸 {width:.0} × {height:.0}");
            }
            LayoutEvent::ListSelected { name, index } => {
                self.status = format!("{name} 选中第 {} 项", index + 1);
            }
            LayoutEvent::ActivePanelClosed { name } => {
                self.status = format!("{name} 已关闭，可用“重新显示设置面板”打开");
            }
            _ => {}
        }
    }

    fn on_event(&mut self, ctx: &mut Context, event: &AppEvent) {
        match event {
            AppEvent::MouseMoved { x, y } => self.pointer = Some((*x, *y)),
            AppEvent::MouseLeft => self.pointer = None,
            AppEvent::TextChanged { name, text } if name == NOTE_EDIT => {
                self.note = text.clone();
                self.status = format!("共享 data 已更新：{text}");
            }
            AppEvent::RegionClicked(name) if name == APPLY => {
                self.status = "子页面按钮 settings/apply 被点击".to_owned();
            }
            AppEvent::RegionClicked(name) if name == ADVANCED_APPLY => {
                self.status = "嵌套面板按钮 settings/advanced/apply 被点击".to_owned();
            }
            AppEvent::RegionClicked(name) if name == SHOW => {
                self.layout.set_active_panel_visible(SETTINGS, true);
                self.status = "设置面板已重新显示".to_owned();
            }
            AppEvent::RegionClicked(name) if name == TOGGLE => {
                let collapsed = self
                    .layout
                    .active_panel_collapsed(SETTINGS)
                    .unwrap_or(false);
                self.layout.set_active_panel_collapsed(SETTINGS, !collapsed);
            }
            AppEvent::RegionClicked(name) if name == RESET => {
                self.layout.set_active_panel_collapsed(SETTINGS, false);
                self.layout
                    .set_active_panel_rect(SETTINGS, (120.0, 130.0, 380.0, 320.0));
                self.layout.set_active_panel_collapsed(NOTES, true);
                self.layout
                    .set_active_panel_rect(NOTES, (540.0, 300.0, 320.0, 240.0));
                self.status = "两个面板已重置".to_owned();
            }
            AppEvent::Key { vk, pressed: true } | AppEvent::TextKey { vk, .. } if *vk == 0x1B => {
                ctx.close();
            }
            _ => {}
        }
    }
}

impl Application for App {
    fn update(&mut self, ctx: &mut Context) {
        for event in self.layout.update(ctx) {
            self.on_layout_event(&event);
        }
        let events = ctx.events().to_vec();
        for event in &events {
            self.on_event(ctx, event);
        }
    }

    fn view(&mut self, ctx: &Context) -> Document {
        let (width, height) = ctx.size();
        let theme = Theme::light();
        let collapsed = self
            .layout
            .active_panel_collapsed(SETTINGS)
            .unwrap_or(false);
        let data = serde_json::to_value(AppData {
            status: self.status.clone(),
            toggle_text: if collapsed {
                "展开设置面板".to_owned()
            } else {
                "收缩设置面板".to_owned()
            },
            note: self.note.clone(),
            panel_title: "设置".to_owned(),
        })
        .expect("序列化 ActivePanel 数据失败");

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

    fn layout() -> AppLayout {
        AppLayout::parse_with_sources(
            include_str!("app.json"),
            &[
                ("settings.json", include_str!("settings.json")),
                ("advanced.json", include_str!("advanced.json")),
                ("notes.json", include_str!("notes.json")),
            ],
        )
        .expect("app.json")
    }

    fn data() -> serde_json::Value {
        serde_json::to_value(AppData {
            status: "尚无事件".to_owned(),
            toggle_text: "收缩设置面板".to_owned(),
            note: "共享".to_owned(),
            panel_title: "设置".to_owned(),
        })
        .expect("data")
    }

    #[test]
    fn app_layout_builds_with_both_panels() {
        let mut layout = layout();
        layout
            .validate_data(&data())
            .expect("绑定应与 AppData 对齐");

        let mut view = View::new(920.0, 640.0);
        layout.build(&mut view, &Theme::light(), &data(), false);
        let document =
            view.build(|text, _slot, size| (text.chars().count() as f32 * size * 0.6, size * 1.25));

        for name in ["settings/__surface", "settings/apply", "notes/__surface"] {
            assert!(
                document.regions.iter().any(|region| region.name == name),
                "{name} 应登记命中区域"
            );
        }
        let edit_names: Vec<String> = document
            .text_edits()
            .iter()
            .filter_map(
                |placement| match document.element_at_path(&placement.path) {
                    Some(cloud_ui_render::Element::TextEdit(edit)) => {
                        Some(edit.region_name.clone())
                    }
                    _ => None,
                },
            )
            .collect();
        assert!(
            edit_names.iter().any(|name| name == "settings/note"),
            "子页面编辑框要带前缀：{edit_names:?}"
        );
        assert_eq!(layout.active_panel_collapsed(NOTES), Some(true));
    }

    #[test]
    fn subpage_shares_data_and_qualified_names() {
        let mut layout = layout();
        assert_eq!(
            layout
                .subpage("settings")
                .expect("子页面")
                .list_selected("options"),
            Some(0)
        );
        assert!(layout.subpage_mut("settings").is_some());
        assert!(layout.subpage("missing").is_none());

        let mut view = View::new(920.0, 640.0);
        layout.build(&mut view, &Theme::light(), &data(), false);
        let document =
            view.build(|text, _slot, size| (text.chars().count() as f32 * size * 0.6, size * 1.25));
        let names: Vec<&str> = document
            .regions
            .iter()
            .map(|region| region.name.as_str())
            .collect();
        let surface = names
            .iter()
            .position(|name| *name == "settings/__surface")
            .expect("面板表面");
        let apply = names
            .iter()
            .position(|name| *name == "settings/apply")
            .expect("子页面按钮");
        assert!(surface < apply, "子页面控件应排在表面之后");
    }
}
