use slint::platform::Key;

/// 将 Slint 的单次主键文本转换为 SET-03 的规范名称；不捕获 IME 文本或固定组件按键。
pub fn shortcut_key(text: &str, shifted: bool) -> Option<String> {
    // Windows 常见中英文键盘布局：Shift 后的数字/标点仍绑定原主键。
    if shifted {
        match text {
            "<" => return Some("Comma".to_owned()),
            "?" => return Some("Slash".to_owned()),
            "!" => return Some("1".to_owned()),
            "@" => return Some("2".to_owned()),
            "#" => return Some("3".to_owned()),
            "$" => return Some("4".to_owned()),
            "%" => return Some("5".to_owned()),
            "^" => return Some("6".to_owned()),
            "&" => return Some("7".to_owned()),
            "*" => return Some("8".to_owned()),
            "(" => return Some("9".to_owned()),
            ")" => return Some("0".to_owned()),
            _ => {}
        }
    }
    match text {
        " " => return Some("Space".to_owned()),
        "," => return Some("Comma".to_owned()),
        "/" => return Some("Slash".to_owned()),
        _ => {}
    }
    if text.len() == 1 && text.bytes().all(|byte| byte.is_ascii_alphanumeric()) {
        return Some(text.to_ascii_uppercase());
    }
    for (key, name) in [
        (Key::F1, "F1"),
        (Key::F2, "F2"),
        (Key::F3, "F3"),
        (Key::F4, "F4"),
        (Key::F5, "F5"),
        (Key::F6, "F6"),
        (Key::F7, "F7"),
        (Key::F8, "F8"),
        (Key::F9, "F9"),
        (Key::F10, "F10"),
        (Key::F11, "F11"),
        (Key::F12, "F12"),
    ] {
        let encoded: slint::SharedString = key.into();
        if text == encoded.as_str() {
            return Some(name.to_owned());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn test_shortcut_keys_are_not_composition_or_fixed_interaction_text() {
        assert_eq!(shortcut_key("k", false), Some("K".to_owned()));
        assert_eq!(shortcut_key(",", false), Some("Comma".to_owned()));
        assert_eq!(shortcut_key("/", false), Some("Slash".to_owned()));
        for text in ["中文", "ab", "\n", "\t", ""] {
            assert_eq!(shortcut_key(text, false), None);
        }
        let key: slint::SharedString = Key::F12.into();
        assert_eq!(shortcut_key(&key, false), Some("F12".to_owned()));
    }

    #[test]
    fn test_shifted_punctuation_and_digits_keep_their_original_binding_key() {
        assert_eq!(shortcut_key("<", true), Some("Comma".to_owned()));
        assert_eq!(shortcut_key("?", true), Some("Slash".to_owned()));
        for (text, key) in ["!", "@", "#", "$", "%", "^", "&", "*", "(", ")"]
            .into_iter()
            .zip(["1", "2", "3", "4", "5", "6", "7", "8", "9", "0"])
        {
            assert_eq!(shortcut_key(text, true).as_deref(), Some(key));
            assert_eq!(shortcut_key(text, false), None);
        }
    }
}
