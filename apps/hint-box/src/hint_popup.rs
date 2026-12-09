//! `hint box` 的辅助窗口：一块圆角面板 + 一个 `text_block`。

use cloud_ui::{
    Application, Context, Edges, StackStyle, TextBlockStyle, Theme, View, WindowOptions,
};
use cloud_ui_render::{Document, FontSlot};

/// 提示信息。
pub(crate) const HINT_TEXT: &str =
    "hint box 的提示信息：鼠标停在 hint 上时显示这个辅助窗口，移出后淡出销毁。";

/// 辅助窗口尺寸（点）。
pub(crate) const POPUP_WIDTH: f32 = 240.0;
pub(crate) const POPUP_HEIGHT: f32 = 72.0;
const POPUP_PADDING: f32 = 10.0;
const POPUP_RADIUS: f32 = 8.0;

/// 辅助窗口内容尺寸（点）。
pub(crate) fn content_size() -> (f32, f32) {
    (POPUP_WIDTH, POPUP_HEIGHT)
}

/// 辅助窗口的创建参数。
pub(crate) fn options() -> WindowOptions {
    WindowOptions {
        title: "hint".to_owned(),
        size: (POPUP_WIDTH, POPUP_HEIGHT),
        minimum_width: Some(POPUP_WIDTH),
        minimum_height: Some(POPUP_HEIGHT),
        opacity: 0.0,
        show_close: false,
        show_maximize: false,
        show_minimize: false,
        allow_resize: false,
        top_most: true,
        no_activate: true,
        movable: false,
        shadow: true,
        corner_radius: POPUP_RADIUS,
        ..WindowOptions::default()
    }
}

/// 辅助窗口里的应用：只画一个提示用的 `text_block`。
pub(crate) struct HintPopup {
    text: String,
}

impl HintPopup {
    pub(crate) fn new(text: impl Into<String>) -> Self {
        Self { text: text.into() }
    }
}

impl Application for HintPopup {
    fn update(&mut self, _ctx: &mut Context) {}

    fn view(&mut self, ctx: &Context) -> Document {
        let theme = Theme::default();
        let (width, height) = ctx.size();
        let mut view = View::new(width, height);
        view.set_dpi(ctx.dpi());
        view.background_rounded(theme.surface, POPUP_RADIUS);
        let content = view.column(
            StackStyle {
                gap: 0.0,
                padding: Edges::all(POPUP_PADDING),
            },
            |ui| {
                let text = ui.text_block(
                    self.text.clone(),
                    TextBlockStyle {
                        size: 13.0,
                        slot: FontSlot::Candidate,
                        family: None,
                        weight: 400,
                        italic: false,
                        color: theme.text,
                        line_spacing: 2.0,
                        auto_text_wrapping: true,
                        max_lines: 0,
                        ellipsis: false,
                    },
                );
                ui.set_width_percent(text, 1.0);
            },
        );
        view.set_width_percent(content, 1.0);
        view.set_height_percent(content, 1.0);
        view.build_with_shaper(ctx)
    }
}
