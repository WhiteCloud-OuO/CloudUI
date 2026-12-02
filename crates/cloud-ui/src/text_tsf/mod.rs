//! TSF 文本存储：让微软拼音等 TSF 输入法拿到自绘编辑框的光标矩形。
//!
//! 自绘编辑框本身不是真正的文本控件，TSF 输入法只看得到 [`ITextStoreACP`](windows::Win32::UI::TextServices::ITextStoreACP)。
//! 这里维护一份「应用程序 ↔ 文本存储」的镜像：
//!
//! - 每帧由 [`crate::app_layout::AppLayout`] 调 [`sync`] 把焦点编辑框的文本 / 选区写进镜像；
//! - 输入法通过文本存储读写时改镜像，并推 [`StoreEvent`] 给窗口层，再由窗口层转成
//!   [`AppEvent::ImeStore`](crate::app::AppEvent::ImeStore) 交给应用；
//! - [`set_caret_rect`] 记录自绘光标的屏幕矩形，文本存储的 `GetTextExt` 直接返回它，
//!   候选窗因此能贴在插入点下方。

#![allow(dead_code)]

pub(crate) mod text_store;

use std::cell::{Cell, RefCell};

use windows::Win32::Foundation::RECT;
use windows::Win32::UI::TextServices::TS_TEXTCHANGE;

/// 文本存储侧收到的修改；偏移都是 UTF-8 字节偏移（转发给编辑核心用）。
pub(crate) enum StoreEvent {
    /// 文本被整段 / 区间改写。
    Edited {
        name: Option<String>,
        text: String,
        anchor: usize,
        caret: usize,
    },
    /// 只移动了选区。
    Selection {
        name: Option<String>,
        anchor: usize,
        caret: usize,
    },
}

/// 应用与文本存储之间的镜像；`anchor` / `caret` 是 UTF-8 字节偏移。
#[derive(Debug, Default)]
struct Mirror {
    name: Option<String>,
    text: String,
    anchor: usize,
    caret: usize,
    /// 输入法改过、应用还没消费；此时不拿旧的编辑框内容覆盖存储。
    pending: bool,
}

thread_local! {
    static MIRROR: RefCell<Mirror> = const { RefCell::new(Mirror {
        name: None,
        text: String::new(),
        anchor: 0,
        caret: 0,
        pending: false,
    }) };
    static EVENTS: RefCell<Vec<StoreEvent>> = const { RefCell::new(Vec::new()) };
    /// 自绘光标的屏幕矩形；`GetTextExt` 直接返回它。
    static CARET: Cell<RECT> = const { Cell::new(RECT { left: 0, top: 0, right: 0, bottom: 0 }) };
}

/// 由窗口层在定位 IME 时写入屏幕坐标的光标矩形。
pub(crate) fn set_caret_rect(rect: RECT) {
    CARET.with(|caret| caret.set(rect));
}

/// `GetTextExt` 读取的光标矩形。
pub(crate) fn caret_rect() -> RECT {
    CARET.with(Cell::get)
}

/// 每帧同步焦点编辑框的文本与选区；返回是否写入了镜像。
///
/// 输入法刚改过、应用还没处理时保持存储里的内容，避免把组合串覆盖回去。
pub(crate) fn sync(name: &str, text: &str, anchor: usize, caret: usize) -> bool {
    MIRROR.with(|mirror| {
        let mut mirror = mirror.borrow_mut();
        if mirror.name.as_deref() != Some(name) {
            mirror.name = Some(name.to_owned());
            mirror.pending = false;
        }
        if mirror.pending && mirror.text != text {
            return false;
        }
        mirror.pending = false;
        if mirror.text != text {
            mirror.text.clear();
            mirror.text.push_str(text);
        }
        mirror.anchor = anchor;
        mirror.caret = caret;
        true
    })
}

/// 没有自绘编辑框持有焦点时调用。
pub(crate) fn clear_focus() {
    MIRROR.with(|mirror| {
        let mut mirror = mirror.borrow_mut();
        mirror.name = None;
        mirror.pending = false;
    });
}

/// 取出输入法对文本存储做过的修改。
pub(crate) fn take_events() -> Vec<StoreEvent> {
    EVENTS.with(|events| std::mem::take(&mut *events.borrow_mut()))
}

/// 文本存储读到的镜像快照。
pub(crate) struct Snapshot {
    pub text: String,
    pub anchor: usize,
    pub caret: usize,
}

/// 读当前镜像。
pub(crate) fn snapshot() -> Snapshot {
    MIRROR.with(|mirror| {
        let mirror = mirror.borrow();
        Snapshot {
            text: mirror.text.clone(),
            anchor: mirror.anchor,
            caret: mirror.caret,
        }
    })
}

/// 文本存储改文本：把 `start..end`（UTF-16）替换成 `inserted`。
pub(crate) fn edit(start: usize, end: usize, inserted: &[u16]) -> TS_TEXTCHANGE {
    MIRROR.with(|mirror| {
        let mut mirror = mirror.borrow_mut();
        let mut units: Vec<u16> = mirror.text.encode_utf16().collect();
        let len = units.len();
        let start = start.min(len);
        let end = end.max(start).min(len);
        units.splice(start..end, inserted.iter().copied());
        let text = String::from_utf16_lossy(&units);
        let caret = utf16_to_byte(&text, start + inserted.len());
        mirror.text = text;
        mirror.caret = caret;
        mirror.anchor = caret;
        mirror.pending = true;
        let change = TS_TEXTCHANGE {
            acpStart: start as i32,
            acpOldEnd: end as i32,
            acpNewEnd: (start + inserted.len()) as i32,
        };
        let event = StoreEvent::Edited {
            name: mirror.name.clone(),
            text: mirror.text.clone(),
            anchor: caret,
            caret,
        };
        drop(mirror);
        EVENTS.with(|events| events.borrow_mut().push(event));
        change
    })
}

/// 文本存储只改选区（UTF-16 偏移）。
pub(crate) fn set_selection(anchor: usize, caret: usize) {
    MIRROR.with(|mirror| {
        let mut mirror = mirror.borrow_mut();
        let text = mirror.text.clone();
        mirror.anchor = utf16_to_byte(&text, anchor);
        mirror.caret = utf16_to_byte(&text, caret);
        let event = StoreEvent::Selection {
            name: mirror.name.clone(),
            anchor: mirror.anchor,
            caret: mirror.caret,
        };
        drop(mirror);
        EVENTS.with(|events| events.borrow_mut().push(event));
    });
}

/// 调试开关：设置 `CLOUDUI_IME_DEBUG=1` 时把 IME 定位过程写到临时目录。
#[cfg(all(windows, feature = "self-drawn-text"))]
pub(crate) fn debug_log(message: impl FnOnce() -> String) {
    use std::io::Write;
    use std::sync::OnceLock;
    static ENABLED: OnceLock<bool> = OnceLock::new();
    if !*ENABLED.get_or_init(|| std::env::var_os("CLOUDUI_IME_DEBUG").is_some()) {
        return;
    }
    let path = std::env::temp_dir().join("cloudui-ime.log");
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = writeln!(file, "{}", message());
    }
}

#[cfg(not(all(windows, feature = "self-drawn-text")))]
pub(crate) fn debug_log(_message: impl FnOnce() -> String) {}

/// UTF-16 码元偏移 → UTF-8 字节偏移（落在字符边界上）。
pub(crate) fn utf16_to_byte(text: &str, units: usize) -> usize {
    if units == 0 {
        return 0;
    }
    let mut seen = 0;
    for (byte, ch) in text.char_indices() {
        if seen >= units {
            return byte;
        }
        seen += ch.len_utf16();
        if seen > units {
            return byte;
        }
    }
    text.len()
}

/// UTF-8 字节偏移 → UTF-16 码元偏移。
pub(crate) fn byte_to_utf16(text: &str, byte: usize) -> usize {
    let mut byte = byte.min(text.len());
    while byte > 0 && !text.is_char_boundary(byte) {
        byte -= 1;
    }
    text[..byte].encode_utf16().count()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utf16(text: &str) -> Vec<u16> {
        text.encode_utf16().collect()
    }

    #[test]
    fn offsets_roundtrip_for_cjk_and_emoji() {
        let text = "a云朵😀b";
        for (byte, _) in text.char_indices() {
            let units = byte_to_utf16(text, byte);
            assert_eq!(utf16_to_byte(text, units), byte);
        }
        assert_eq!(byte_to_utf16(text, text.len()), utf16(text).len());
    }

    #[test]
    fn store_edit_updates_mirror_and_emits_event() {
        clear_focus();
        sync("note", "abc", 3, 3);
        let caret_units = byte_to_utf16("abc", 3);
        let change = edit(caret_units, caret_units, &utf16("云"));
        assert_eq!(change.acpStart, 3);
        assert_eq!(change.acpNewEnd, 4);

        let events = take_events();
        match &events[0] {
            StoreEvent::Edited {
                name: Some(name),
                text,
                anchor,
                caret,
            } => {
                assert_eq!(name, "note");
                assert_eq!(text, "abc云");
                assert_eq!((*anchor, *caret), (6, 6));
            }
            _ => panic!("期望收到 Edited 事件"),
        }
        assert_eq!(snapshot().text, "abc云");
    }

    #[test]
    fn sync_keeps_ime_edit_until_app_applies() {
        clear_focus();
        sync("note", "abc", 3, 3);
        edit(3, 3, &utf16("云"));
        take_events();

        // 应用还没消费：旧的编辑框内容不能覆盖存储。
        assert!(!sync("note", "abc", 3, 3));
        assert_eq!(snapshot().text, "abc云");

        // 应用写回之后同步清掉 pending。
        assert!(sync("note", "abc云", 6, 6));
        assert_eq!(snapshot().text, "abc云");
    }

    #[test]
    fn selection_change_emits_event() {
        clear_focus();
        sync("note", "abc云", 3, 3);
        take_events();
        set_selection(0, 3);
        match &take_events()[0] {
            StoreEvent::Selection {
                name: Some(name),
                anchor,
                caret,
            } => {
                assert_eq!(name, "note");
                assert_eq!((*anchor, *caret), (0, 3));
            }
            _ => panic!("期望收到 Selection 事件"),
        }
    }
}
