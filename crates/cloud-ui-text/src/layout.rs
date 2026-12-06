//! 文本布局：断行、光标 / 选区矩形与点击命中。
//!
//! 这一层只做几何，不画任何东西。`View` 用返回的行位置输出文字，再用 `caret` /
//! `selection` 画光标和选区。

use unicode_segmentation::UnicodeSegmentation;

use crate::{Cursor, Editor, MASK};

/// 布局参数。
#[derive(Debug, Clone, Copy)]
pub struct LayoutStyle {
    /// 内容可用宽度（点）。
    pub width: f32,
    /// 是否自动换行；单行编辑框传 `false`。
    pub wrap: bool,
    /// 行高（点）。
    pub line_height: f32,
    /// 行与行之间的额外间距（点）；单行忽略。
    pub line_gap: f32,
}

/// 一行文字在显示文本里的范围。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Line {
    pub start: usize,
    pub end: usize,
    pub y: f32,
    pub width: f32,
}

/// 光标矩形（相对编辑框内容左上角）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Caret {
    pub x: f32,
    pub y: f32,
    pub height: f32,
    /// 光标所在行，便于滚动。
    pub line: usize,
}

/// 一行的可点击边界（显示文本 byte 位置 + x）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextStop {
    pub pos: usize,
    pub x: f32,
}

/// 矩形（相对编辑框内容左上角）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LayoutRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// 一次布局结果。
#[derive(Debug, Clone, PartialEq)]
pub struct TextLayout {
    pub lines: Vec<Line>,
    /// 每行的边界；`stops[line]` 从行首到行尾。
    pub stops: Vec<Vec<TextStop>>,
    pub caret: Caret,
    pub selection: Vec<LayoutRect>,
    pub content_width: f32,
    pub content_height: f32,
}

/// 按宽度与换行设置排版 `editor`；`measure` 返回一段显示文本的像素宽度。
pub fn layout(
    editor: &Editor,
    style: LayoutStyle,
    mut measure: impl FnMut(&str) -> f32,
) -> TextLayout {
    let display = editor.display_text();
    let text = display.as_ref();
    let line_height = style.line_height.max(1.0);
    let line_gap = style.line_gap.max(0.0);
    let line_step = line_height + line_gap;
    let width = style.width.max(1.0);
    let mut lines = Vec::new();
    let mut line_start = 0;
    let mut line_y = 0.0;
    let mut line_width = 0.0;
    let mut last_break: Option<(usize, f32)> = None;

    fn push_line<F: FnMut(&str) -> f32>(
        lines: &mut Vec<Line>,
        text: &str,
        start: usize,
        end: usize,
        y: f32,
        measure: &mut F,
    ) {
        lines.push(Line {
            start,
            end,
            y,
            width: measure(&text[start..end]),
        });
    }

    for (index, grapheme) in text.grapheme_indices(true) {
        if grapheme == "\n" {
            push_line(&mut lines, text, line_start, index, line_y, &mut measure);
            line_y += line_step;
            line_start = index + grapheme.len();
            line_width = 0.0;
            last_break = None;
            continue;
        }
        let grapheme_width = measure(grapheme);
        if style.wrap && line_width + grapheme_width > width && index > line_start {
            let (break_at, _) = last_break
                .filter(|(at, _)| *at > line_start)
                .unwrap_or((index, line_width));
            push_line(&mut lines, text, line_start, break_at, line_y, &mut measure);
            line_y += line_step;
            line_start = break_at;
            line_width = measure(&text[line_start..index]);
            last_break = None;
        }
        line_width += grapheme_width;
        if grapheme == " " {
            last_break = Some((index + grapheme.len(), line_width));
        }
    }
    push_line(
        &mut lines,
        text,
        line_start,
        text.len(),
        line_y,
        &mut measure,
    );

    let mut stops = Vec::with_capacity(lines.len());
    for line in &lines {
        let mut row = vec![TextStop {
            pos: line.start,
            x: 0.0,
        }];
        for (offset, grapheme) in text[line.start..line.end].grapheme_indices(true) {
            let pos = line.start + offset + grapheme.len();
            row.push(TextStop {
                pos,
                x: measure(&text[line.start..pos]),
            });
        }
        stops.push(row);
    }

    let caret_pos = display_position(editor, editor.cursor().caret);
    let caret_line = lines
        .iter()
        .rposition(|line| line.start <= caret_pos)
        .unwrap_or(0);
    let line = lines[caret_line];
    let caret_x = measure(&text[line.start..caret_pos.clamp(line.start, line.end)]);
    let caret = Caret {
        x: caret_x,
        y: line.y,
        height: line_height,
        line: caret_line,
    };

    let range = display_range(editor, editor.cursor());
    let mut selection = Vec::new();
    for line in &lines {
        let start = range.start.max(line.start).min(line.end);
        let end = range.end.min(line.end).max(start);
        if end > start {
            let x = measure(&text[line.start..start]);
            let width = measure(&text[line.start..end]) - x;
            selection.push(LayoutRect {
                x,
                y: line.y,
                width: width.max(0.0),
                height: line_height,
            });
        }
    }

    let content_width = lines.iter().map(|line| line.width).fold(0.0, f32::max);
    // 行间距只加在行之间，最后一行后面不再多留。
    let gaps = lines.len().saturating_sub(1) as f32;
    let content_height = (lines.len() as f32 * line_height + gaps * line_gap).max(line_height);
    TextLayout {
        lines,
        stops,
        caret,
        selection,
        content_width,
        content_height,
    }
}

impl TextLayout {
    /// 显示文本里任意位置（byte）的插入光标矩形；越界时夹到首 / 尾。
    pub fn caret_rect_at(&self, pos: usize) -> Option<LayoutRect> {
        let end = self.lines.last()?.end;
        let pos = pos.min(end);
        let index = self
            .lines
            .iter()
            .rposition(|line| line.start <= pos)
            .unwrap_or(0);
        let line = self.lines[index];
        let x = self.stops[index]
            .iter()
            .rev()
            .find(|stop| stop.pos <= pos)
            .map_or(0.0, |stop| stop.x);
        Some(LayoutRect {
            x,
            y: line.y,
            width: 1.0,
            height: self.caret.height,
        })
    }

    /// 把内容坐标 `(x, y)` 换成编辑器光标；超出编辑框时夹到首 / 尾。
    pub fn hit_test(&self, editor: &Editor, x: f32, y: f32) -> Cursor {
        // 有行间距时，两行 y 之差就是实际行步长。
        let step = self.line_step();
        let index = ((y / step).floor().max(0.0) as usize).min(self.lines.len() - 1);
        self.cursor_at_line_x(editor, index, x, false)
    }

    /// 行步长（行高 + 行间距）；只有一行时按行高。
    pub fn line_step(&self) -> f32 {
        self.lines
            .get(1)
            .map(|line| line.y - self.lines[0].y)
            .filter(|step| *step > 0.0)
            .unwrap_or_else(|| self.caret.height.max(1.0))
    }

    /// 当前光标所在行。
    pub fn caret_line(&self) -> usize {
        self.caret.line.min(self.lines.len().saturating_sub(1))
    }

    /// 当前视觉行的行首 / 行尾（自动换行后的行，不只是 `\n`）。
    pub fn line_home_cursor(&self, editor: &Editor, extend: bool) -> Cursor {
        let index = self.caret_line();
        let pos = original_position(editor, self.lines[index].start);
        self.make_cursor(editor, pos, extend)
    }

    /// 当前视觉行的行尾。
    pub fn line_end_cursor(&self, editor: &Editor, extend: bool) -> Cursor {
        let index = self.caret_line();
        let pos = original_position(editor, self.lines[index].end);
        self.make_cursor(editor, pos, extend)
    }

    /// 上 / 下移到目标视觉行，`x` 是保留的列位置。
    pub fn vertical_cursor(
        &self,
        editor: &Editor,
        target_line: usize,
        x: f32,
        extend: bool,
    ) -> Cursor {
        self.cursor_at_line_x(editor, target_line, x, extend)
    }

    fn cursor_at_line_x(&self, editor: &Editor, index: usize, x: f32, extend: bool) -> Cursor {
        let index = index.min(self.lines.len().saturating_sub(1));
        let row = &self.stops[index];
        let local = x.max(0.0);
        let mut previous_x = 0.0;
        let mut previous_pos = self.lines[index].start;
        let mut pos = self.lines[index].end;
        for stop in row {
            if local <= stop.x {
                pos = if local - previous_x < stop.x - local {
                    previous_pos
                } else {
                    stop.pos
                };
                break;
            }
            previous_x = stop.x;
            previous_pos = stop.pos;
        }
        let pos = original_position(editor, pos);
        self.make_cursor(editor, pos, extend)
    }

    fn make_cursor(&self, editor: &Editor, pos: usize, extend: bool) -> Cursor {
        if extend {
            Cursor::span(editor.cursor().anchor, pos)
        } else {
            Cursor::at(pos)
        }
    }
}

fn display_position(editor: &Editor, pos: usize) -> usize {
    if editor.is_password() {
        editor.text()[..pos].graphemes(true).count() * MASK.len()
    } else {
        pos
    }
}

fn display_range(editor: &Editor, cursor: Cursor) -> std::ops::Range<usize> {
    let range = cursor.selection();
    display_position(editor, range.start)..display_position(editor, range.end)
}

fn original_position(editor: &Editor, display: usize) -> usize {
    if !editor.is_password() {
        return display;
    }
    let count = editor.text().graphemes(true).count();
    let index = (display / MASK.len()).min(count);
    editor
        .text()
        .grapheme_indices(true)
        .nth(index)
        .map_or(editor.text().len(), |(at, _)| at)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TextType;

    fn measure(text: &str) -> f32 {
        text.graphemes(true).count() as f32 * 10.0
    }

    fn style(width: f32, wrap: bool) -> LayoutStyle {
        LayoutStyle {
            width,
            wrap,
            line_height: 20.0,
            line_gap: 0.0,
        }
    }

    /// 行间距只加在行之间：行步长 = 行高 + 间距，光标高度仍是行高。
    #[test]
    fn line_gap_adds_space_between_lines_and_hit_test_follows_it() {
        let editor = Editor::new("abcdef");
        let layout = layout(
            &editor,
            LayoutStyle {
                width: 35.0,
                wrap: true,
                line_height: 20.0,
                line_gap: 6.0,
            },
            measure,
        );
        assert_eq!(layout.lines[1].y, 26.0);
        assert_eq!(layout.caret.height, 20.0);
        assert_eq!(layout.content_height, 46.0);
        // 第二行（y 26..46）里 x=10 落在第 4 个字符前。
        assert_eq!(layout.hit_test(&editor, 10.0, 40.0).caret, 4);
    }

    #[test]
    fn single_line_caret_sits_at_the_end() {
        let editor = Editor::new("abc");
        let layout = layout(&editor, style(100.0, false), measure);
        assert_eq!(layout.lines.len(), 1);
        assert_eq!(
            layout.caret,
            Caret {
                x: 30.0,
                y: 0.0,
                height: 20.0,
                line: 0
            }
        );
        assert_eq!(layout.content_height, 20.0);
    }

    #[test]
    fn caret_rect_at_maps_any_offset_to_its_line() {
        let editor = Editor::new("abcdef");
        let layout = layout(&editor, style(35.0, true), measure);
        // 第一行 0..3、第二行 3..6，每 10 点一个字符。
        let start = layout.caret_rect_at(0).expect("line 0");
        assert_eq!((start.x, start.y), (0.0, 0.0));
        let middle = layout.caret_rect_at(4).expect("line 1");
        assert_eq!((middle.x, middle.y), (10.0, 20.0));
        let end = layout.caret_rect_at(99).expect("clamped to end");
        assert_eq!((end.x, end.y), (30.0, 20.0));
    }

    #[test]
    fn wraps_when_the_line_is_full() {
        let editor = Editor::new("abcdef");
        let layout = layout(&editor, style(35.0, true), measure);
        assert_eq!(layout.lines.len(), 2);
        assert_eq!((layout.lines[0].start, layout.lines[0].end), (0, 3));
        assert_eq!((layout.lines[1].start, layout.lines[1].end), (3, 6));
        assert_eq!(layout.caret.x, 30.0);
        assert_eq!(layout.caret.y, 20.0);
        assert_eq!(layout.content_height, 40.0);
    }

    #[test]
    fn vertical_and_line_navigation_follow_wrapped_lines() {
        let mut editor = Editor::new("abcdef");
        editor.set_cursor(Cursor::at(4));
        let text_layout = layout(&editor, style(35.0, true), measure);
        // 第 0 行 0..3、第 1 行 3..6；列位置 10 点 = 一个字符。
        let up = text_layout.vertical_cursor(&editor, 0, 10.0, false);
        assert_eq!(up.caret, 1);
        let down = text_layout.vertical_cursor(&editor, 1, 10.0, false);
        assert_eq!(down.caret, 4);

        assert_eq!(text_layout.line_home_cursor(&editor, false).caret, 3);
        assert_eq!(text_layout.line_end_cursor(&editor, false).caret, 6);

        // Shift 保留原锚点。
        editor.set_cursor(Cursor::span(0, 4));
        let text_layout = layout(&editor, style(35.0, true), measure);
        let extended = text_layout.vertical_cursor(&editor, 0, 10.0, true);
        assert_eq!(extended.anchor, 0);
        assert_eq!(extended.caret, 1);
    }

    #[test]
    fn explicit_newlines_start_new_lines() {
        let editor = Editor::new("ab\ncd");
        let layout = layout(&editor, style(100.0, true), measure);
        assert_eq!(layout.lines.len(), 2);
        assert_eq!(layout.caret.x, 20.0);
        assert_eq!(layout.caret.y, 20.0);
    }

    #[test]
    fn selection_becomes_line_rects() {
        let mut editor = Editor::new("abcdef");
        editor.set_cursor(Cursor::span(1, 5));
        let layout = layout(&editor, style(100.0, false), measure);
        assert_eq!(layout.selection.len(), 1);
        assert_eq!(layout.selection[0].x, 10.0);
        assert_eq!(layout.selection[0].width, 40.0);
        assert_eq!(layout.selection[0].height, 20.0);
    }

    #[test]
    fn hit_test_finds_the_nearest_boundary() {
        let editor = Editor::new("abc");
        let layout = layout(&editor, style(100.0, false), measure);
        assert_eq!(layout.hit_test(&editor, 12.0, 5.0).caret, 1);
        assert_eq!(layout.hit_test(&editor, 2.0, 5.0).caret, 0);
        assert_eq!(layout.hit_test(&editor, 90.0, 5.0).caret, 3);
    }

    #[test]
    fn password_layout_uses_masked_positions() {
        let mut editor = Editor::new("ab").text_type(TextType::PasswordText);
        editor.set_cursor(Cursor::at(2));
        let layout = layout(&editor, style(100.0, false), measure);
        assert_eq!(layout.caret.x, 20.0);
        assert_eq!(layout.hit_test(&editor, 5.0, 0.0).caret, 1);
    }

    #[test]
    fn empty_text_still_has_one_line() {
        let editor = Editor::new("");
        let layout = layout(&editor, style(100.0, false), measure);
        assert_eq!(layout.lines.len(), 1);
        assert_eq!(layout.caret.x, 0.0);
    }
}
