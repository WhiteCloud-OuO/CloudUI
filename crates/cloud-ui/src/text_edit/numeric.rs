//! `numeric_mode` 的纯文本校验：只允许数字、最左侧负号与最多一个小数点。
//!
//! 输入中间态允许空串、`-`、`12.`；删除可以把文本暂时变成 `.2` / `-.2`，
//! 最终由 `NumberBox` 在提交时修正。粘贴 / 赋值会先 trim，再按整段校验。

/// 整段文本是否符合数字输入规则。
///
/// 允许：空串、`-`、`123`、`-123`、`123.`、`-123.45`。
/// 拒绝：`.`、`-.`、`.5`、`-.5`、`1.2.3`、`--1`、`1-2`、字母、空格等。
pub(crate) fn valid(text: &[u16]) -> bool {
    let mut index = 0;
    if text.first() == Some(&(b'-' as u16)) {
        index = 1;
    }
    let mut digits = 0;
    let mut dot = false;
    while index < text.len() {
        let unit = text[index];
        if (b'0' as u16..=b'9' as u16).contains(&unit) {
            digits += 1;
        } else if unit == b'.' as u16 {
            if dot || digits == 0 {
                return false;
            }
            dot = true;
        } else {
            return false;
        }
        index += 1;
    }
    true
}

/// 在 `start..end` 插入 `insert` 后整段是否仍然合法。
pub(crate) fn replace_allowed(text: &[u16], start: usize, end: usize, insert: &[u16]) -> bool {
    let start = start.min(text.len());
    let end = end.min(text.len()).max(start);
    let mut result = Vec::with_capacity(text.len() - (end - start) + insert.len());
    result.extend_from_slice(&text[..start]);
    result.extend_from_slice(insert);
    result.extend_from_slice(&text[end..]);
    valid(&result)
}

/// 在 `start..end` 插入一个字符后整段是否仍然合法。
pub(crate) fn insert_allowed(text: &[u16], start: usize, end: usize, ch: char) -> bool {
    let mut buffer = [0u16; 2];
    replace_allowed(text, start, end, ch.encode_utf16(&mut buffer))
}

/// 程序赋值 / 粘贴用：去掉首尾空白，整段合法时返回 trim 后的文本。
pub(crate) fn normalize(text: &str) -> Option<String> {
    let text = text.trim();
    let units: Vec<u16> = text.encode_utf16().collect();
    valid(&units).then(|| text.to_owned())
}

/// 整数输入中间态：只允许 0-9，数值不超过 `max`；空串允许。
pub(crate) fn integer_valid(text: &[u16], max: u32) -> bool {
    if text.is_empty() {
        return true;
    }
    let mut value: u64 = 0;
    for unit in text {
        if !(b'0' as u16..=b'9' as u16).contains(unit) {
            return false;
        }
        value = value
            .saturating_mul(10)
            .saturating_add(u64::from(unit - b'0' as u16));
        if value > u64::from(max) {
            return false;
        }
    }
    true
}

/// 在 `start..end` 插入 `insert` 后整段是否仍是合法整数。
pub(crate) fn integer_replace_allowed(
    text: &[u16],
    start: usize,
    end: usize,
    insert: &[u16],
    max: u32,
) -> bool {
    let start = start.min(text.len());
    let end = end.min(text.len()).max(start);
    let mut result = Vec::with_capacity(text.len() - (end - start) + insert.len());
    result.extend_from_slice(&text[..start]);
    result.extend_from_slice(insert);
    result.extend_from_slice(&text[end..]);
    integer_valid(&result, max)
}

/// 在 `start..end` 插入一个字符后整段是否仍是合法整数。
pub(crate) fn integer_insert_allowed(
    text: &[u16],
    start: usize,
    end: usize,
    ch: char,
    max: u32,
) -> bool {
    let mut buffer = [0u16; 2];
    integer_replace_allowed(text, start, end, ch.encode_utf16(&mut buffer), max)
}

/// 程序赋值 / 粘贴用：去掉首尾空白，整段是 `min..=max` 的整数时返回文本；空串允许。
pub(crate) fn integer_normalize(text: &str, min: u32, max: u32) -> Option<String> {
    let text = text.trim();
    let units: Vec<u16> = text.encode_utf16().collect();
    if !integer_valid(&units, max) {
        return None;
    }
    if units.is_empty() {
        return Some(String::new());
    }
    let value = text.parse::<u32>().ok()?;
    (value >= min).then(|| text.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(text: &str, expected: bool) {
        let units: Vec<u16> = text.encode_utf16().collect();
        assert_eq!(valid(&units), expected, "{text:?}");
    }

    #[test]
    fn accepts_intermediate_and_complete_numbers() {
        for text in ["", "-", "1", "-1", "1.", "-1.", "1.2", "-1.2", "0.5"] {
            check(text, true);
        }
    }

    #[test]
    fn rejects_misplaced_sign_dot_and_foreign_characters() {
        for text in [
            ".", "-.", ".5", "-.5", "1..2", "1.2.3", "--1", "1-2", "1a", "+1", " ", "1 ",
        ] {
            check(text, false);
        }
    }

    #[test]
    fn insertion_is_checked_against_the_whole_result() {
        let units = |text: &str| -> Vec<u16> { text.encode_utf16().collect() };

        assert!(insert_allowed(&units(""), 0, 0, '-'));
        assert!(!insert_allowed(&units(""), 0, 0, '.'));
        assert!(insert_allowed(&units("1"), 1, 1, '.'));
        assert!(!insert_allowed(&units("1."), 2, 2, '.'));
        assert!(!insert_allowed(&units("1.2"), 3, 3, '.'));

        // 选区替换后可能变成合法或非法，按完整结果判断。
        assert!(!insert_allowed(&units("1.2"), 0, 1, '-'));
        assert!(insert_allowed(&units("1.2"), 0, 1, '0'));
        assert!(replace_allowed(&units("1.2"), 0, 3, &units("-2.5")));
        assert!(!replace_allowed(&units(""), 0, 0, &units("-2.5云朵")));
    }

    #[test]
    fn normalization_trims_but_does_not_extract_a_prefix() {
        assert_eq!(normalize("  -2.5 "), Some("-2.5".to_owned()));
        assert_eq!(normalize(""), Some(String::new()));
        assert_eq!(normalize("-2.5云朵"), None);
        assert_eq!(normalize("-2.5 云朵"), None);
        assert_eq!(normalize(" "), Some(String::new()));
    }

    #[test]
    fn integer_mode_accepts_digits_up_to_the_maximum() {
        let check = |text: &str, expected: bool| {
            let units: Vec<u16> = text.encode_utf16().collect();
            assert_eq!(integer_valid(&units, 255), expected, "{text:?}");
        };
        for text in ["", "0", "7", "25", "255", "000"] {
            check(text, true);
        }
        for text in ["256", "1000", "-1", "+1", "1.0", "a", " 1", "1 "] {
            check(text, false);
        }
    }

    #[test]
    fn integer_insertion_rechecks_the_whole_result() {
        let units = |text: &str| -> Vec<u16> { text.encode_utf16().collect() };
        assert!(integer_insert_allowed(&units("25"), 2, 2, '5', 255));
        assert!(!integer_insert_allowed(&units("25"), 2, 2, '6', 255));
        assert!(!integer_insert_allowed(&units("255"), 3, 3, '0', 255));
        assert!(integer_insert_allowed(&units("256"), 2, 3, '5', 255));
    }

    #[test]
    fn integer_normalization_keeps_the_boundaries() {
        assert_eq!(integer_normalize(" 42 ", 0, 255), Some("42".to_owned()));
        assert_eq!(integer_normalize("", 0, 255), Some(String::new()));
        assert_eq!(integer_normalize("256", 0, 255), None);
        assert_eq!(integer_normalize("-1", 0, 255), None);
        assert_eq!(integer_normalize("1.0", 0, 255), None);
    }
}
