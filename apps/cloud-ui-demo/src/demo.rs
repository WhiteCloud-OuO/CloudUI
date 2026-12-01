//! 主窗口后端：状态、事件、对话框、托盘与动态数据；界面在 `demo.json`。
//!
//! 事件按控件拆成独立方法（`on_click_button` / `on_theme_button` / `on_dropdown_edit` 等），
//! `Application::update` 只用 `route!` 组合调用，不再写一个巨大的 `match event`。

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use cloud_ui::{
    AppEvent, AppLayout, Application, CLOSE_ACTION, Context, Decorations, MAXIMIZE_ACTION,
    MINIMIZE_ACTION, MessageDialog, TextInputDialog, TextListDialog, Theme, TrayEvent, View,
    WindowId, WindowMask, WindowOptions,
};
use cloud_ui_render::Document;
use serde::Serialize;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::UI::WindowsAndMessaging::{
    SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SetForegroundWindow, SetWindowPos,
};

use crate::TEXT_LIST;
use crate::child::Child;
use crate::list_popup::ListPopup;
use crate::p0::P0Demo;

/// 下拉列表辅助窗口与按钮之间的垂直间隔（物理像素）。
const LIST_POPUP_GAP: i32 = 8;

/// `demo.json` 的数据绑定字段；用结构体生成 data，字段名由编译器检查。
#[derive(Serialize)]
struct DemoData {
    dpi_text: String,
    dialog_result_text: String,
    theme_label: String,
    typed: String,
    typed_text: String,
    double_click_text: String,
    wrap_label: String,
    radio0: bool,
    radio1: bool,
    radio2: bool,
    radio_value_text: String,
    radio_event_text: String,
    radio20: bool,
    radio21: bool,
    radio22: bool,
    radio2_value_text: String,
    radio2_event_text: String,
    check_a: bool,
    check_b: bool,
    check_event_text: String,
    switch_a: bool,
    switch_b: bool,
    switch_event_text: String,
    slide_value: i64,
    slide_text: String,
    dropdown_text: String,
    dropdown_expanded: bool,
    dropdown_expanded_edit: bool,
    notes: String,
    wrap_notes: bool,
    list_selected_text: String,
    click_text: String,
    mask_label: String,
    list_dialog_label: String,
}

pub(crate) struct Demo {
    layout: AppLayout,
    clicks: u32,
    pointer: Option<(f32, f32)>,
    typed: String,
    notes: String,
    /// 多行编辑框是否自动换行；`false` 时底部出水平滚动条。
    wrap_notes: bool,
    light: bool,
    masked: bool,
    dialog_result: Option<u8>,
    list_dialog_result: Option<i32>,
    /// 最近一次双击的区域名（文本列表行是 `名字#原下标`）。
    double_click: Option<String>,
    /// 单选按钮组当前选中的下标（0 / 1 / 2）。
    radio_choice: usize,
    /// 第二组单选按钮当前选中的下标。
    radio_choice2: usize,
    /// 最近一次单选按钮状态改变。
    radio_event: Option<String>,
    /// 第二组最近一次状态改变。
    radio_event2: Option<String>,
    /// 第一个复选框是否选中。
    check_a: bool,
    /// 第二个复选框是否选中（初始选中）。
    check_b: bool,
    /// 最近一次复选框状态改变。
    check_event: Option<String>,
    /// 第一个开关是否打开。
    switch_a: bool,
    /// 第二个开关是否打开（初始打开）。
    switch_b: bool,
    /// 最近一次开关状态改变。
    switch_event: Option<String>,
    /// 数值滑轨当前值。
    slide_value: i64,
    /// 下拉按钮的文本（标签和 windowless edit 共用）。
    dropdown_text: String,
    /// 标签模式下拉按钮的展开状态。
    dropdown_expanded: bool,
    /// 编辑模式下拉按钮的展开状态。
    dropdown_expanded_edit: bool,
    /// 辅助窗口里点中的文本；主窗口下一帧取走并写进下拉按钮。
    list_selection: Rc<RefCell<Option<String>>>,
    /// 文本列表辅助窗口是否已经打开。
    list_open: Rc<Cell<bool>>,
    /// 当前文本列表辅助窗口；收起下拉按钮时关掉它。
    list_window: Option<WindowId>,
    /// 列表窗口锚定的下拉按钮名。
    list_anchor: Option<String>,
    /// 当前主题是否浅色；辅助窗口共享它来跟着一起换色。
    light_flag: Rc<Cell<bool>>,
}

impl Demo {
    /// 带一段长文本的初始状态：多行编辑框一打开就能看到水平滚动条。
    pub(crate) fn new(layout: AppLayout) -> Self {
        Self {
            layout,
            notes: "第一行：普通内容\n第二行：这是一段特别特别长的文本，用来验证多行编辑框底部的水平滚动条；拖动或滚轮都能滚动。\n第三行\n第四行\n第五行\n第六行\n第七行\n第八行\n第九行：结尾。".to_owned(),
            check_b: true,
            switch_b: true,
            slide_value: 50,
            dropdown_text: "下拉式按钮".to_owned(),
            clicks: 0,
            pointer: None,
            typed: String::new(),
            wrap_notes: true,
            light: false,
            masked: false,
            dialog_result: None,
            list_dialog_result: None,
            double_click: None,
            radio_choice: 0,
            radio_choice2: 0,
            radio_event: None,
            radio_event2: None,
            check_a: false,
            check_event: None,
            switch_a: false,
            switch_event: None,
            dropdown_expanded: false,
            dropdown_expanded_edit: false,
            list_selection: Rc::new(RefCell::new(None)),
            list_open: Rc::new(Cell::new(false)),
            list_window: None,
            list_anchor: None,
            light_flag: Rc::new(Cell::new(false)),
        }
    }

    fn theme(&self) -> Theme {
        if self.light {
            Theme::light()
        } else {
            Theme::dark()
        }
    }

    /// 打开文本列表辅助窗口；同一时间只开一个，位置锚定在下拉按钮下方。
    fn open_list_window(&mut self, ctx: &Context, name: &str) {
        if self.list_open.get() {
            return;
        }
        let Some((_, _, width, _)) = ctx.region_screen_rect(name) else {
            return;
        };
        let scale = ctx.dpi() as f32 / 96.0;
        let popup_width = (width as f32 / scale).max(180.0);
        let popup_height = 260.0;
        self.list_open.set(true);
        let Some(id) = ctx.open_window(
            WindowOptions {
                title: "选择文本".to_owned(),
                size: (popup_width, popup_height),
                min_size: None,
                // 无标题栏的下拉列表；置顶才会压在分层主窗口上面，且不允许用户拖动。
                decorations: Decorations::None,
                top_most: true,
                movable: false,
                shadow: true,
                corner_radius: 8.0,
                ..WindowOptions::default()
            },
            ListPopup::new(
                self.list_selection.clone(),
                self.list_open.clone(),
                ctx.hwnd(),
                self.light_flag.clone(),
            ),
        ) else {
            self.list_open.set(false);
            return;
        };
        self.list_window = Some(id);
        self.list_anchor = Some(name.to_owned());
        self.position_list_window(ctx, name);
    }

    /// 把辅助窗口重新锚定到下拉按钮下方。
    fn position_list_window(&self, ctx: &Context, name: &str) {
        let Some(id) = self.list_window else {
            return;
        };
        let Some((left, top, _width, height)) = ctx.region_screen_rect(name) else {
            return;
        };
        let margin = ctx.shadow_margin();
        unsafe {
            let _ = SetWindowPos(
                HWND(id.raw() as _),
                None,
                left - margin,
                top + height + LIST_POPUP_GAP - margin,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }

    /// 收起下拉按钮时关掉文本列表辅助窗口。
    fn close_list_window(&mut self) {
        if let Some(id) = self.list_window.take() {
            id.close();
        }
        self.list_anchor = None;
        self.list_open.set(false);
    }
    /// 当前帧交给 JSON 数据绑定的值。
    fn data(&self, width: f32, height: f32, dpi: u32) -> DemoData {
        DemoData {
            dpi_text: format!("DPI {dpi} · 客户区 {width:.0} × {height:.0} 点"),
            dialog_result_text: self.dialog_result.map_or_else(
                || "对话框结果：—".to_owned(),
                |result| format!("对话框结果：{result}"),
            ),
            theme_label: if self.light { "深色" } else { "浅色" }.to_owned(),
            typed: self.typed.clone(),
            typed_text: format!("输入：{}", self.typed),
            double_click_text: self
                .double_click
                .as_deref()
                .map_or_else(|| "双击：—".to_owned(), |name| format!("双击：{name}")),
            wrap_label: if self.wrap_notes {
                "多行：横向"
            } else {
                "多行：换行"
            }
            .to_owned(),
            radio0: self.radio_choice == 0,
            radio1: self.radio_choice == 1,
            radio2: self.radio_choice == 2,
            radio_value_text: format!("true 序号：{}", self.radio_choice),
            radio_event_text: self.radio_event.as_deref().map_or_else(
                || "最近改变：—".to_owned(),
                |event| format!("最近改变：{event}"),
            ),
            radio20: self.radio_choice2 == 0,
            radio21: self.radio_choice2 == 1,
            radio22: self.radio_choice2 == 2,
            radio2_value_text: format!("true 序号：{}", self.radio_choice2),
            radio2_event_text: self.radio_event2.as_deref().map_or_else(
                || "最近改变：—".to_owned(),
                |event| format!("最近改变：{event}"),
            ),
            check_a: self.check_a,
            check_b: self.check_b,
            check_event_text: self.check_event.as_deref().map_or_else(
                || "最近改变：—".to_owned(),
                |event| format!("最近改变：{event}"),
            ),
            switch_a: self.switch_a,
            switch_b: self.switch_b,
            switch_event_text: self.switch_event.as_deref().map_or_else(
                || "最近改变：—".to_owned(),
                |event| format!("最近改变：{event}"),
            ),
            slide_value: self.slide_value,
            slide_text: format!("{} / 100", self.slide_value),
            dropdown_text: self.dropdown_text.clone(),
            dropdown_expanded: self.dropdown_expanded,
            dropdown_expanded_edit: self.dropdown_expanded_edit,
            notes: self.notes.clone(),
            wrap_notes: self.wrap_notes,
            list_selected_text: self.layout.list_selected("list").map_or_else(
                || "列表盒（选中：无）".to_owned(),
                |index| format!("列表盒（选中：第 {} 项）", index + 1),
            ),
            click_text: format!("点我（{}）", self.clicks),
            mask_label: if self.masked {
                "关闭蒙版"
            } else {
                "窗口蒙版"
            }
            .to_owned(),
            list_dialog_label: match self.list_dialog_result {
                Some(index) => format!("列表对话框（{index}）"),
                None => "列表对话框".to_owned(),
            },
        }
    }

    fn toggle_list(&mut self, ctx: &Context, name: &str, expanded: bool) {
        if expanded {
            self.open_list_window(ctx, name);
        } else {
            self.close_list_window();
        }
    }

    fn on_pointer(&mut self, _ctx: &mut Context, event: &AppEvent) {
        match event {
            AppEvent::MouseMoved { x, y } => self.pointer = Some((*x, *y)),
            AppEvent::MouseLeft => self.pointer = None,
            _ => {}
        }
    }

    fn on_window_moved(&mut self, ctx: &mut Context, event: &AppEvent) {
        if matches!(event, AppEvent::Moved)
            && let Some(name) = self.list_anchor.clone()
        {
            self.position_list_window(ctx, &name);
        }
    }

    fn on_double_click(&mut self, _ctx: &mut Context, event: &AppEvent) {
        if let AppEvent::RegionDoubleClicked(name) = event {
            self.double_click = Some(name.clone());
        }
    }

    fn on_text(&mut self, _ctx: &mut Context, event: &AppEvent) {
        if let AppEvent::Text(text) = event {
            self.typed.push_str(text);
        }
    }

    fn on_escape(&mut self, ctx: &mut Context, event: &AppEvent) {
        if let AppEvent::Key { vk, pressed: true } | AppEvent::TextKey { vk, .. } = event
            && *vk == 0x1B
        {
            ctx.close();
        }
    }

    fn on_tray(&mut self, ctx: &mut Context, event: &AppEvent) {
        if let AppEvent::Tray(event) = event {
            match event {
                TrayEvent::LeftClick | TrayEvent::DoubleClick => ctx.show(),
                TrayEvent::RightClick => {}
                TrayEvent::Menu(id) => match id.as_str() {
                    "show" => ctx.show(),
                    "hide" => ctx.hide(),
                    "quit" => ctx.close(),
                    _ => {}
                },
            }
        }
    }

    region_button!(on_click_button, "click", |demo, _ctx| {
        demo.clicks += 1;
    });

    region_button!(on_text_input_button, "text_input", |demo, _ctx| {
        let dialog = TextInputDialog::new(
            "单行文本输入",
            "请输入一行文本；确定返回内容，取消返回默认值。",
            false,
            "默认\n文本",
        );
        demo.typed = dialog.show();
    });

    region_button!(on_text_box_input_button, "text_box_input", |demo, _ctx| {
        let dialog = TextInputDialog::new(
            "多行文本输入",
            "可以输入多行；确定返回内容，取消返回默认值。",
            true,
            "第一行\n第二行",
        );
        demo.notes = dialog.show();
    });

    region_button!(on_theme_button, "theme", |demo, _ctx| {
        demo.light = !demo.light;
        demo.light_flag.set(demo.light);
        if let Some(id) = demo.list_window {
            unsafe {
                let _ = InvalidateRect(Some(HWND(id.raw() as _)), None, false);
            }
        }
    });

    region_button!(on_notes_wrap_button, "notes_wrap", |demo, _ctx| {
        demo.wrap_notes = !demo.wrap_notes;
    });

    region_button!(on_mask_button, "mask", |demo, _ctx| {
        demo.masked = !demo.masked;
    });

    region_button!(on_dialog_button, "dialog", |demo, _ctx| {
        let mut dialog = MessageDialog::new(
            "消息对话框",
            "这是一个同步消息对话框。\n点下面任意一个按钮返回下标。",
            "warning",
            &["确定", "取消"],
        );
        // 对话框是类：属性在 `show` 之前改才有效。
        dialog.style.text_size = Some(15.0);
        demo.dialog_result = Some(dialog.show());
    });

    region_button!(on_list_dialog_button, "list_dialog", |demo, _ctx| {
        let dialog = TextListDialog::new(
            "选择一项",
            "请选择列表中的一项；确定返回选中项下标，取消返回 -1。",
            TEXT_LIST.iter().copied(),
        );
        demo.list_dialog_result = Some(dialog.show());
    });

    region_button!(on_p0_button, "p0_demo", |_demo, ctx| {
        match P0Demo::new() {
            Ok(p0) => {
                if let Some(id) = ctx.open_window(p0.window_options(), p0) {
                    // 从分层主窗口打开系统窗口时，新窗口可能只显示不激活；测试页主动置前。
                    unsafe {
                        let _ = SetForegroundWindow(HWND(id.raw() as _));
                    }
                }
            }
            Err(error) => tracing::error!(%error, "P0 布局加载失败"),
        }
    });

    region_button!(on_open_button, "open", |_demo, ctx| {
        match Child::new() {
            Ok(child) => {
                let _ = ctx.open_window(child.window_options(), child);
            }
            Err(error) => tracing::error!(%error, "子窗口布局加载失败"),
        }
    });

    region_button!(on_hide_button, "hide", |_demo, ctx| {
        ctx.hide();
    });

    region_button!(on_minimize_button, MINIMIZE_ACTION, |_demo, ctx| {
        ctx.minimize();
    });

    region_button!(on_maximize_button, MAXIMIZE_ACTION, |_demo, ctx| {
        ctx.toggle_maximize();
    });

    region_button!(on_close_button, CLOSE_ACTION, |_demo, ctx| {
        ctx.close();
    });

    radio_group!(on_radio_demo, "radio-", radio_choice, radio_event);
    radio_group!(on_radio_demo2, "radio2-", radio_choice2, radio_event2);

    bool_control!(on_check_a, CheckBoxChanged, "check-a", check_a, check_event);
    bool_control!(on_check_b, CheckBoxChanged, "check-b", check_b, check_event);
    bool_control!(
        on_switch_a,
        SwitchChanged,
        "switch-a",
        switch_a,
        switch_event
    );
    bool_control!(
        on_switch_b,
        SwitchChanged,
        "switch-b",
        switch_b,
        switch_event
    );

    fn on_slide(&mut self, _ctx: &mut Context, event: &AppEvent) {
        if let AppEvent::SlideRailChanged { value, .. } = event {
            self.slide_value = *value;
        }
    }

    fn on_dropdown_label(&mut self, ctx: &mut Context, event: &AppEvent) {
        if let AppEvent::DropDownButtonChanged { name, expanded } = event
            && name == "dropdown-label"
        {
            self.dropdown_expanded = *expanded;
            self.toggle_list(ctx, name, *expanded);
        }
    }

    fn on_dropdown_edit(&mut self, ctx: &mut Context, event: &AppEvent) {
        match event {
            AppEvent::DropDownButtonChanged { name, expanded } if name == "dropdown-edit" => {
                self.dropdown_expanded_edit = *expanded;
                self.toggle_list(ctx, name, *expanded);
            }
            AppEvent::TextChanged { name, text } if name == "dropdown-edit/edit" => {
                self.dropdown_text = text.clone();
            }
            _ => {}
        }
    }

    fn on_input_text(&mut self, _ctx: &mut Context, event: &AppEvent) {
        if let AppEvent::TextChanged { name, text } = event
            && name == "input"
        {
            self.typed = text.clone();
        }
    }

    fn on_notes_text(&mut self, _ctx: &mut Context, event: &AppEvent) {
        if let AppEvent::TextChanged { name, text } = event
            && name == "notes"
        {
            self.notes = text.clone();
        }
    }

    fn on_list_popup_selection(&mut self) {
        if let Some(text) = self.list_selection.borrow_mut().take() {
            self.list_window = None;
            self.list_anchor = None;
            self.dropdown_text = text;
            self.dropdown_expanded = false;
            self.dropdown_expanded_edit = false;
        }
    }
}

impl Application for Demo {
    fn update(&mut self, ctx: &mut Context) {
        let _ = self.layout.update(ctx);
        let events = ctx.events().to_vec();
        for event in &events {
            route!(
                self,
                ctx,
                event;
                on_pointer,
                on_window_moved,
                on_double_click,
                on_text,
                on_escape,
                on_tray,
                on_click_button,
                on_text_input_button,
                on_text_box_input_button,
                on_theme_button,
                on_notes_wrap_button,
                on_mask_button,
                on_dialog_button,
                on_list_dialog_button,
                on_p0_button,
                on_open_button,
                on_hide_button,
                on_minimize_button,
                on_maximize_button,
                on_close_button,
                on_radio_demo,
                on_radio_demo2,
                on_check_a,
                on_check_b,
                on_switch_a,
                on_switch_b,
                on_slide,
                on_dropdown_label,
                on_dropdown_edit,
                on_input_text,
                on_notes_text,
            );
        }
        // 主页面 list_box 的选中状态由 AppLayout 维护；update 里已经取走布局事件。
        self.on_list_popup_selection();
        ctx.set_mask(self.masked.then(|| WindowMask::dim(0.35)));
    }

    fn view(&mut self, ctx: &Context) -> Document {
        let (width, height) = ctx.size();
        let theme = self.theme();
        let data = serde_json::to_value(self.data(width, height, ctx.dpi()))
            .expect("序列化 demo 数据失败");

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

    #[test]
    fn demo_layout_builds() {
        let layout = AppLayout::parse(include_str!("demo.json")).expect("demo.json");
        let mut demo = Demo::new(layout);
        let theme = demo.theme();
        let data =
            serde_json::to_value(demo.data(820.0, 1180.0, 96)).expect("序列化 demo 数据失败");
        demo.layout
            .validate_data(&data)
            .expect("demo.json 绑定应与 DemoData 对齐");
        let mut view = View::new(820.0, 1180.0);
        demo.layout.build(&mut view, &theme, &data, false);
        let _ =
            view.build(|text, _slot, size| (text.chars().count() as f32 * size * 0.6, size * 1.25));
    }
}
