/// ARCH-04 §7.2 配置格式检查，空组合合法（禁用）；不做系统注册或冲突检测。
pub fn is_valid_hotkey(value: &str) -> bool {
    super::shortcuts::is_valid_shortcut(super::ShortcutCommand::ShowApp, value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_registered_hotkey_format_accepts_empty_and_supported_keys() {
        for value in [
            "",
            "Ctrl+Alt+Space",
            "Ctrl+Alt+Shift+Super+A",
            "Alt+9",
            "Ctrl+F1",
            "Ctrl+F12",
        ] {
            assert!(is_valid_hotkey(value), "{value}");
        }
        for value in [
            "Ctrl+",
            "Ctrl+Ctrl+A",
            "Alt+Ctrl+A",
            "Meta+A",
            "ctrl+A",
            "Ctrl+F0",
            "Ctrl+F13",
            "Ctrl+F01",
            "Ctrl+a",
            "Ctrl+Enter",
        ] {
            assert!(!is_valid_hotkey(value), "{value}");
        }
    }
}
