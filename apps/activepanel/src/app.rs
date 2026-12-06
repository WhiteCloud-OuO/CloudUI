//! ActivePanel demo 后端：转发拖动 / 缩放 / 收缩事件与子页面控件事件，页面在 JSON 里。

use std::path::{Path, PathBuf};

use cloud_ui::{
    AppEvent, AppLayout, Application, Context, LayoutEvent, PanelLayoutSnapshot, Theme, View,
};
use cloud_ui_render::Document;
use serde::Serialize;

/// `app.json` 里的面板名与主页面按钮名。
const SETTINGS: &str = "settings";
const NOTES: &str = "notes";
const TOGGLE: &str = "toggle";
const RESET: &str = "reset";
/// 子页面里的控件名（事件里带 `settings/` 前缀）。
const NOTE_EDIT: &str = "settings/note";
const COUNT_EDIT: &str = "settings/count";
const APPLY: &str = "settings/apply";
const ADVANCED_APPLY: &str = "settings/advanced/apply";

/// `app.json` / 子页面的数据绑定字段。
#[derive(Serialize)]
struct AppData {
    status: String,
    toggle_text: String,
    note: String,
    count: String,
    panel_title: String,
}

pub(crate) struct App {
    layout: AppLayout,
    pointer: Option<(f32, f32)>,
    /// 最近一次面板 / 子页面事件，显示在主页面标签里。
    status: String,
    /// 子页面编辑框的内容，回填进共享 data。
    note: String,
    /// 数字编辑框（numeric_mode）的内容。
    count: String,
    /// 面板层级 / 几何持久化文件；`None` 表示不落盘（测试 / 无状态运行）。
    save_path: Option<PathBuf>,
    /// 最近一次成功保存的快照，避免重复写文件。
    saved: PanelLayoutSnapshot,
}

/// demo 的默认持久化位置：`%APPDATA%\CloudUI\activepanel-panels.json`。
pub(crate) fn default_snapshot_path() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("CloudUI")
        .join("activepanel-panels.json")
}

impl App {
    #[cfg(test)]
    pub(crate) fn new(layout: AppLayout) -> Self {
        Self::with_snapshot(layout, None)
    }

    /// 用可选的快照文件启动；文件存在时恢复面板顺序、位置、尺寸与可见性。
    pub(crate) fn with_snapshot(mut layout: AppLayout, save_path: Option<PathBuf>) -> Self {
        if let Some(path) = &save_path
            && let Some(snapshot) = read_snapshot(path)
        {
            layout.apply_panel_snapshot(&snapshot);
        }
        let saved = layout.panel_snapshot();
        Self {
            layout,
            pointer: None,
            status: "尚无事件".to_owned(),
            note: "子页面与主页面共享同一份 data".to_owned(),
            count: "-12.5".to_owned(),
            save_path,
            saved,
        }
    }

    fn save_snapshot(&mut self) {
        let Some(path) = &self.save_path else {
            return;
        };
        let snapshot = self.layout.panel_snapshot();
        if snapshot == self.saved {
            return;
        }
        self.saved = snapshot.clone();
        if let Err(error) = write_snapshot(path, &snapshot) {
            tracing::warn!(%error, "保存 ActivePanel 快照失败");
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
            AppEvent::TextChanged { name, text } if name == COUNT_EDIT => {
                self.count = text.clone();
                self.status = format!("数字框已更新：{text}");
            }
            AppEvent::RegionClicked(name) if name == APPLY => {
                self.status = "子页面按钮 settings/apply 被点击".to_owned();
            }
            AppEvent::RegionClicked(name) if name == ADVANCED_APPLY => {
                self.status = "嵌套面板按钮 settings/advanced/apply 被点击".to_owned();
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
                self.save_snapshot();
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
        let mut dirty = false;
        for event in self.layout.update(ctx) {
            dirty |= matches!(
                event,
                LayoutEvent::ActivePanelChanged { .. }
                    | LayoutEvent::ActivePanelLayerChanged { .. }
            );
            self.on_layout_event(&event);
        }
        let events = ctx.events().to_vec();
        for event in &events {
            self.on_event(ctx, event);
        }
        if dirty {
            self.save_snapshot();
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
            count: self.count.clone(),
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

fn read_snapshot(path: &Path) -> Option<PanelLayoutSnapshot> {
    let text = std::fs::read_to_string(path).ok()?;
    match serde_json::from_str(&text) {
        Ok(snapshot) => Some(snapshot),
        Err(error) => {
            tracing::warn!(%error, path = %path.display(), "读取 ActivePanel 快照失败");
            None
        }
    }
}

fn write_snapshot(path: &Path, snapshot: &PanelLayoutSnapshot) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let text = serde_json::to_string_pretty(snapshot)
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))?;
    std::fs::write(path, text)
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
            count: "-12.5".to_owned(),
            panel_title: "设置".to_owned(),
        })
        .expect("data")
    }

    #[test]
    fn snapshot_round_trips_through_file() {
        let mut app = App::new(layout());
        app.layout
            .set_active_panel_rect(SETTINGS, (30.0, 40.0, 300.0, 200.0));
        let snapshot = app.layout.panel_snapshot();
        let path = std::env::temp_dir().join(format!(
            "activepanel-test-{}-{}.json",
            std::process::id(),
            snapshot.order.len()
        ));
        write_snapshot(&path, &snapshot).expect("写快照");
        let app = App::with_snapshot(layout(), Some(path.clone()));
        let _ = std::fs::remove_file(&path);
        assert_eq!(
            app.layout.active_panel_rect(SETTINGS),
            Some((30.0, 40.0, 300.0, 200.0))
        );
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
        if cfg!(feature = "self-drawn-text") {
            assert!(
                document
                    .regions
                    .iter()
                    .any(|region| region.name == "settings/note")
            );
        } else {
            assert!(
                edit_names.iter().any(|name| name == "settings/note"),
                "子页面编辑框要带前缀：{edit_names:?}"
            );
        }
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
