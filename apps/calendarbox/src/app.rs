//! CalendarBox demo 后端：日期选择、月份模式与状态展示；页面在 `app.json`。

use cloud_ui::{AppEvent, AppLayout, Application, Context, LayoutEvent, Theme, View};
use cloud_ui_render::Document;
use serde::Serialize;

/// 两个日历控件在 `app.json` 里的名字。
const DATE: &str = "date";
const MONTHS: &str = "months";
/// 外部切换第一个日历月份模式的按钮。
const TOGGLE: &str = "toggle-month";

/// `app.json` 的数据绑定字段。
#[derive(Serialize)]
struct AppData {
    date_status: String,
    months_status: String,
    toggle_text: String,
}

pub(crate) struct App {
    layout: AppLayout,
    pointer: Option<(f32, f32)>,
    /// 最近一次 `LayoutEvent::CalendarChanged` 选中的日期。
    last_picked: Option<String>,
    /// 第一帧 `AppLayout::build` 之后日历控件才存在，补一帧让状态标签读到真实值。
    ready: bool,
}

impl App {
    pub(crate) fn new(layout: AppLayout) -> Self {
        Self {
            layout,
            pointer: None,
            last_picked: None,
            ready: false,
        }
    }

    fn status(&self, name: &str, label: &str) -> String {
        let date = self
            .layout
            .calendar_selected(name)
            .map(|date| date.to_iso())
            .unwrap_or_else(|| "未选择".to_owned());
        let mode = match self.layout.calendar_month_mode(name) {
            Some(true) => "月份模式",
            Some(false) => "日期模式",
            None => "未创建",
        };
        let picked = if name == DATE {
            self.last_picked
                .as_deref()
                .map(|date| format!("；最近选择 {date}"))
                .unwrap_or_default()
        } else {
            String::new()
        };
        format!("{label}：{date}；{mode}{picked}")
    }

    fn on_pointer(&mut self, event: &AppEvent) {
        match event {
            AppEvent::MouseMoved { x, y } => self.pointer = Some((*x, *y)),
            AppEvent::MouseLeft => self.pointer = None,
            _ => {}
        }
    }

    fn on_event(&mut self, ctx: &mut Context, event: &AppEvent, popup_was_open: bool) {
        match event {
            AppEvent::RegionClicked(name) if name == TOGGLE => {
                let mode = !self.layout.calendar_month_mode(DATE).unwrap_or(false);
                self.layout.set_calendar_month_mode(DATE, mode);
            }
            AppEvent::Key { vk, pressed: true } | AppEvent::TextKey { vk, .. }
                if *vk == 0x1B && !popup_was_open =>
            {
                // 日历窗口开着时 Esc 只收起日历；主窗口自己再收一次会连程序一起关掉。
                ctx.close();
            }
            _ => {}
        }
    }
}

impl Application for App {
    fn update(&mut self, ctx: &mut Context) {
        let popup_was_open = self.layout.popup_open();
        for event in self.layout.update(ctx) {
            if let LayoutEvent::CalendarChanged { name, date } = event
                && name == DATE
            {
                self.last_picked = Some(date.to_iso());
            }
        }
        let events = ctx.events().to_vec();
        for event in &events {
            self.on_pointer(event);
            self.on_event(ctx, event, popup_was_open);
        }
    }

    fn view(&mut self, ctx: &Context) -> Document {
        let (width, height) = ctx.size();
        let theme = Theme::light();
        let mode = self.layout.calendar_month_mode(DATE).unwrap_or(false);
        let data = serde_json::to_value(AppData {
            date_status: self.status(DATE, "日期框"),
            months_status: self.status(MONTHS, "初始月份模式"),
            toggle_text: if mode {
                "切换回日期模式".to_owned()
            } else {
                "切换到月份模式".to_owned()
            },
        })
        .expect("序列化 CalendarBox 数据失败");

        let mut view = View::new(width, height);
        view.set_dpi(ctx.dpi());
        if let Some((x, y)) = self.pointer {
            view.pointer(x, y);
        }
        self.layout
            .build(&mut view, &theme, &data, ctx.is_maximized());
        if !self.ready {
            self.ready = true;
            ctx.request_redraw();
        }
        view.build(|text, slot, size| ctx.measure_text(text, slot, size))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data() -> serde_json::Value {
        serde_json::to_value(AppData {
            date_status: "日期框：2026-11-30；日期模式".to_owned(),
            months_status: "初始月份模式：2026-11-15；月份模式".to_owned(),
            toggle_text: "切换到月份模式".to_owned(),
        })
        .expect("data")
    }

    #[test]
    fn app_layout_builds() {
        let layout = AppLayout::parse(include_str!("app.json")).expect("app.json");
        let mut app = App::new(layout);
        let data = data();
        app.layout
            .validate_data(&data)
            .expect("app.json 绑定应与 AppData 对齐");
        let mut view = View::new(760.0, 560.0);
        app.layout.build(&mut view, &Theme::light(), &data, false);
        let _ =
            view.build(|text, _slot, size| (text.chars().count() as f32 * size * 0.6, size * 1.25));
    }

    #[test]
    fn month_mode_accessors_target_each_calendar() {
        let layout = AppLayout::parse(include_str!("app.json")).expect("app.json");
        let mut app = App::new(layout);
        let mut view = View::new(760.0, 560.0);
        app.layout.build(&mut view, &Theme::light(), &data(), false);

        assert_eq!(app.layout.calendar_month_mode(DATE), Some(false));
        assert_eq!(app.layout.calendar_month_mode(MONTHS), Some(true));
        assert!(app.layout.set_calendar_month_mode(DATE, true));
        assert_eq!(app.layout.calendar_month_mode(DATE), Some(true));
        assert_eq!(app.layout.calendar_month_mode("missing"), None);
        assert!(!app.layout.set_calendar_month_mode("missing", true));
    }
}
