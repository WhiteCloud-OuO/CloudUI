//! 文本列表辅助窗口后端。
//!
//! 这是控件层「手动下拉列表」的回归示例，不是页面 JSON 的一部分；
//! ComboBox / CalendarBox 这类内置复合控件的辅助窗口由控件自己管理。

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use cloud_ui::{AppEvent, Application, Context, StackStyle, TextListState, Theme, View};
use cloud_ui_render::Document;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::InvalidateRect;

use crate::TEXT_LIST;

pub(crate) struct ListPopup {
    selection: Rc<RefCell<Option<String>>>,
    open: Rc<Cell<bool>>,
    main_hwnd: HWND,
    light: Rc<Cell<bool>>,
    pointer: Option<(f32, f32)>,
    state: TextListState,
}

impl ListPopup {
    pub(crate) fn new(
        selection: Rc<RefCell<Option<String>>>,
        open: Rc<Cell<bool>>,
        main_hwnd: HWND,
        light: Rc<Cell<bool>>,
    ) -> Self {
        Self {
            selection,
            open,
            main_hwnd,
            light,
            pointer: None,
            state: TextListState::default(),
        }
    }

    fn on_pointer(&mut self, _ctx: &mut Context, event: &AppEvent) {
        match event {
            AppEvent::MouseMoved { x, y } => self.pointer = Some((*x, *y)),
            AppEvent::MouseLeft => self.pointer = None,
            _ => {}
        }
    }

    fn on_popup_row(&mut self, ctx: &mut Context, event: &AppEvent) {
        if let AppEvent::RegionClicked(name) = event
            && let Some(index) = name
                .strip_prefix("popup#")
                .and_then(|index| index.parse::<usize>().ok())
            && let Some(text) = TEXT_LIST.get(index)
        {
            *self.selection.borrow_mut() = Some((*text).to_owned());
            self.open.set(false);
            unsafe {
                let _ = InvalidateRect(Some(self.main_hwnd), None, false);
            }
            ctx.close();
        }
    }
}

impl Drop for ListPopup {
    fn drop(&mut self) {
        self.open.set(false);
    }
}

impl Application for ListPopup {
    fn update(&mut self, ctx: &mut Context) {
        let events = ctx.events().to_vec();
        for event in &events {
            route!(self, ctx, event; on_pointer, on_popup_row);
        }
    }

    fn view(&mut self, ctx: &Context) -> Document {
        let (width, height) = ctx.size();
        let theme = if self.light.get() {
            Theme::light()
        } else {
            Theme::dark()
        };
        let items: Vec<String> = TEXT_LIST.iter().map(|text| (*text).to_owned()).collect();
        let mut view = View::new(width, height);
        view.set_dpi(ctx.dpi());
        if let Some((x, y)) = self.pointer {
            view.pointer(x, y);
        }
        view.background_rounded(theme.surface, 8.0);
        view.column(StackStyle::padded(0.0, 4.0), |ui| {
            let mut style = theme.text_list();
            style.auto_height = false;
            style.height = Some((height - 8.0).max(120.0));
            style.width = Some((width - 8.0).max(120.0));
            style.show_border = false;
            ui.text_list("popup", &items, "", false, style, self.state.clone());
        });
        view.build(|text, slot, size| ctx.measure_text(text, slot, size))
    }
}
