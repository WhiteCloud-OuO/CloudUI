//! P0 控件窗口后端：状态、事件与自绘画布；界面在 `p0.json`。

use cloud_ui::{
    AppEvent, AppLayout, Application, Context, LayoutError, LayoutEvent, Rect,
    SelfDrawingPanelStyle, SelfDrawingPanelText, Theme, View, WindowOptions,
};
use cloud_ui_render::Document;
use serde::Serialize;

/// `p0.json` 的数据绑定字段。
#[derive(Serialize)]
struct P0Data {
    combo_status: String,
    calendar_status: String,
    numeric: String,
    numeric_text: String,
    page_height: f32,
    canvas_text: String,
    tiles: Vec<serde_json::Value>,
    tile_status: String,
}

pub(crate) struct P0Demo {
    layout: AppLayout,
    numeric: String,
    combo_status: String,
    calendar_status: String,
    canvas_clicks: u32,
    tile_selected: bool,
    tile_status: String,
    pointer: Option<(f32, f32)>,
}

impl P0Demo {
    pub(crate) fn new() -> Result<Self, LayoutError> {
        let mut layout = AppLayout::parse_with_sources(
            include_str!("p0.json"),
            &[("pages/p0-page.json", include_str!("pages/p0-page.json"))],
        )?;
        // 自绘面板是规则允许的 Rust / 画布级例外：JSON 只留位置，绘制由后端注册。
        layout.register_custom("p0-canvas", |view, theme, _data, name| {
            let theme = *theme;
            let canvas = view.self_drawing_panel(
                name,
                SelfDrawingPanelStyle::filled(theme.surface_alt, 8.0),
                move |panel| {
                    let height = panel.height();
                    panel.rect(
                        Rect::new(8.0, 8.0, 4.0, (height - 16.0).max(1.0)),
                        2.0,
                        theme.accent,
                    );
                    panel.text_centered(
                        "自绘面板 · 点我",
                        Rect::new(0.0, 0.0, panel.width(), height),
                        SelfDrawingPanelText::new(theme.font_size, theme.text),
                    );
                    panel.region(
                        "p0-canvas/click",
                        Rect::new(0.0, 0.0, panel.width(), height),
                    );
                },
            );
            view.set_width_percent(canvas, 1.0);
            view.set_height(canvas, 72.0);
            canvas
        });
        Ok(Self {
            layout,
            numeric: "42".to_owned(),
            combo_status: "未选择".to_owned(),
            calendar_status: "2026-11-15".to_owned(),
            canvas_clicks: 0,
            tile_selected: true,
            tile_status: "悬停 / 左键 / 右键试试".to_owned(),
            pointer: None,
        })
    }

    /// P0 窗口的窗口选项；布局文件管标题 / 尺寸 / 边框，最小尺寸归后端。
    pub(crate) fn window_options(&self) -> WindowOptions {
        let mut options = self.layout.window();
        options.minimum_width = Some(560.0);
        options.minimum_height = Some(480.0);
        options
    }

    fn on_pointer(&mut self, _ctx: &mut Context, event: &AppEvent) {
        match event {
            AppEvent::MouseMoved { x, y } => self.pointer = Some((*x, *y)),
            AppEvent::MouseLeft => self.pointer = None,
            _ => {}
        }
    }

    region_button!(on_canvas, "p0-canvas/click", |demo, _ctx| {
        demo.canvas_clicks += 1;
    });

    fn on_escape(&mut self, ctx: &mut Context, event: &AppEvent) {
        if let AppEvent::Key { vk, pressed: true } = event
            && *vk == 0x1B
            && !self.layout.popup_open()
        {
            ctx.close();
        }
    }

    fn on_combo_layout_event(&mut self, event: &LayoutEvent) {
        match event {
            LayoutEvent::ComboChanged { index, .. } => {
                self.combo_status = format!("选中下标 {index}");
            }
            LayoutEvent::ComboTextChanged { text, .. } => {
                self.combo_status = format!("文字 {text}");
            }
            _ => {}
        }
    }

    fn on_calendar_layout_event(&mut self, event: &LayoutEvent) {
        if let LayoutEvent::CalendarChanged { date, .. } = event {
            self.calendar_status = date.to_iso();
        }
    }

    fn on_tile_layout_event(&mut self, event: &LayoutEvent) {
        match event {
            LayoutEvent::TileGridClicked { name, index } if name == "p0-tiles" => {
                if *index == 2 {
                    self.tile_selected = !self.tile_selected;
                }
                self.tile_status = format!("左键格子 {index}");
            }
            LayoutEvent::TileGridSecondaryClicked { name, index } if name == "p0-tiles" => {
                self.tile_status = format!("右键格子 {index}");
            }
            LayoutEvent::TileGridHovered { name, index } if name == "p0-tiles" => {
                self.tile_status = match index {
                    Some(index) => format!("悬停格子 {index}"),
                    None => "指针离开方格".to_owned(),
                };
            }
            _ => {}
        }
    }
}

impl Application for P0Demo {
    fn update(&mut self, ctx: &mut Context) {
        let layout_events = self.layout.update(ctx);
        let events = ctx.events().to_vec();
        for event in &events {
            route!(
                self,
                ctx,
                event;
                on_pointer,
                on_canvas,
                on_escape,
            );
        }
        for event in layout_events {
            if let LayoutEvent::TextChanged { name, text } = &event
                && name == "p0-number"
            {
                self.numeric = text.clone();
            }
            self.on_combo_layout_event(&event);
            self.on_calendar_layout_event(&event);
            self.on_tile_layout_event(&event);
        }
    }

    fn view(&mut self, ctx: &Context) -> Document {
        let (width, height) = ctx.size();
        let theme = Theme::default();
        let data = serde_json::to_value(P0Data {
            combo_status: self.combo_status.clone(),
            calendar_status: self.calendar_status.clone(),
            numeric: self.numeric.clone(),
            numeric_text: format!("值：{}", self.numeric),
            page_height: (height - 210.0).max(260.0),
            canvas_text: format!("自绘面板点击：{} 次", self.canvas_clicks),
            tiles: tile_demo_items(self.tile_selected),
            tile_status: self.tile_status.clone(),
        })
        .expect("序列化 P0 数据失败");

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

fn tile_demo_items(selected: bool) -> Vec<serde_json::Value> {
    vec![
        serde_json::json!({ "text": "甲", "x": 0, "y": 0 }),
        serde_json::json!({ "text": "┌", "x": 15, "y": 0, "slot": "item_number" }),
        serde_json::json!({
            "text": "无",
            "x": 70,
            "y": 0,
            "kind": "control",
            "selected": selected
        }),
        serde_json::json!({ "text": "✿", "x": 0, "y": 15 }),
        serde_json::json!({ "text": "♥", "x": 15, "y": 15 }),
        serde_json::json!({
            "text": "浊゛",
            "x": 70,
            "y": 15,
            "kind": "control",
            "selected": false
        }),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn p0_layout_builds() {
        let mut p0 = P0Demo::new().expect("p0.json");
        let theme = Theme::default();
        let data = serde_json::to_value(P0Data {
            combo_status: "未选择".to_owned(),
            calendar_status: "2026-11-15".to_owned(),
            numeric: "42".to_owned(),
            numeric_text: "值：42".to_owned(),
            page_height: 990.0,
            canvas_text: "自绘面板点击：0 次".to_owned(),
            tiles: tile_demo_items(true),
            tile_status: "悬停 / 左键 / 右键试试".to_owned(),
        })
        .expect("序列化 P0 数据失败");
        p0.layout
            .validate_data(&data)
            .expect("p0.json 绑定应与 P0Data 对齐");
        let mut view = View::new(820.0, 1200.0);
        p0.layout.build(&mut view, &theme, &data, false);
        let document =
            view.build(|text, _slot, size| (text.chars().count() as f32 * size * 0.6, size * 1.25));
        assert!(
            document
                .regions
                .iter()
                .any(|region| region.name == "p0-canvas/click"),
            "custom 画布应注册命中区域"
        );
        assert!(
            document
                .regions
                .iter()
                .any(|region| region.name == "p0-tiles.tile_grid.0")
        );
    }
}
