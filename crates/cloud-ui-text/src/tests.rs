use super::*;

#[test]
fn backspace_removes_a_whole_grapheme() {
    let mut editor = Editor::new("a👨‍👩‍👧‍👦e\u{301}");
    assert!(editor.backspace());
    assert_eq!(editor.text(), "a👨‍👩‍👧‍👦");
    assert!(editor.backspace());
    assert_eq!(editor.text(), "a");
}

#[test]
fn insert_replaces_the_selection() {
    let mut editor = Editor::new("hello world");
    editor.set_cursor(Cursor::span(6, 11));
    assert!(editor.insert("there"));
    assert_eq!(editor.text(), "hello there");
    assert_eq!(editor.cursor(), Cursor::at(11));
}

#[test]
fn word_movement_and_selection() {
    let text = "one two three";
    assert_eq!(next_word(text, 0), 3);
    assert_eq!(next_word(text, 3), 7);
    assert_eq!(prev_word(text, 13), 8);
    assert_eq!(word_at(text, 9), 8..13);

    let mut editor = Editor::new(text);
    editor.set_cursor(Cursor::at(0));
    editor.move_horizontal(true, true, false);
    assert_eq!(editor.cursor().caret, 3);
    editor.move_horizontal(true, true, true);
    assert_eq!(editor.cursor().selection(), 3..7);
}

#[test]
fn external_text_clamps_the_cursor() {
    let mut editor = Editor::new("abcdef");
    editor.set_cursor(Cursor::at(5));
    assert!(editor.set_text("abc"));
    assert_eq!(editor.cursor().caret, 3);
    assert!(!editor.set_text("abc"));
}

#[test]
fn preedit_is_not_text_until_committed() {
    let mut editor = Editor::new("ab");
    editor.set_cursor(Cursor::at(1));
    editor.set_preedit("nihao", Some((5, 5)));
    assert_eq!(editor.text(), "ab");
    assert_eq!(editor.preedit().map(|p| p.text.as_str()), Some("nihao"));
    assert!(editor.commit_preedit());
    assert_eq!(editor.text(), "anihaob");
    assert_eq!(editor.preedit(), None);

    editor.set_preedit("x", None);
    assert!(editor.cancel_preedit());
    assert_eq!(editor.text(), "anihaob");
}

#[test]
fn preedit_commit_replaces_the_selection() {
    let mut editor = Editor::new("hello");
    editor.set_cursor(Cursor::span(0, 5));
    editor.set_preedit("你好", None);
    assert!(editor.commit_preedit());
    assert_eq!(editor.text(), "你好");
}

#[test]
fn max_length_counts_graphemes() {
    let mut editor = Editor::new("ab").max_length(Some(3));
    assert!(editor.insert("c"));
    assert!(!editor.insert("d"));
    assert_eq!(editor.text(), "abc");

    let mut editor = Editor::new("").max_length(Some(2));
    assert!(editor.insert("👨‍👩‍👧‍👦x"));
    assert_eq!(editor.text(), "👨‍👩‍👧‍👦x");
}

#[test]
fn numeric_filters_input() {
    let mut editor = Editor::new("").numeric(true);
    assert!(editor.insert("a1b2"));
    assert_eq!(editor.text(), "12");
    editor.paste("x3");
    assert_eq!(editor.text(), "123");
}

#[test]
fn password_hides_each_grapheme() {
    let editor = Editor::new("ab👨‍👩‍👧‍👦").password(true);
    assert_eq!(editor.display_text(), "•••");
}

#[test]
fn cut_copy_and_paste() {
    let mut editor = Editor::new("hello");
    editor.set_cursor(Cursor::span(0, 2));
    assert_eq!(editor.copy(), Some("he"));
    assert_eq!(editor.cut().as_deref(), Some("he"));
    assert_eq!(editor.text(), "llo");
    assert!(editor.paste("he"));
    assert_eq!(editor.text(), "hello");
}
