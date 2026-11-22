use crate::{DesktopSettings, ShortcutCommand};

/// SET-03 的格式、标准编辑保留键和跨作用域冲突错误。
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum ShortcutError {
    /// 修饰键、主键或规范化格式不合法。
    #[error("invalid shortcut combination")]
    Format,
    /// 该组合属于不可覆盖的标准文本编辑操作。
    #[error("shortcut reserved for text editing")]
    Reserved,
    /// 相同实际组合已经配置给另一功能。
    #[error("shortcut conflicts with {0:?}")]
    Conflict(ShortcutCommand),
}

fn valid_key(key: &str, global: bool) -> bool {
    key == "Space"
        || (!global && matches!(key, "Comma" | "Slash"))
        || (key.len() == 1
            && key
                .bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit()))
        || key
            .strip_prefix('F')
            .and_then(|n| n.parse::<u8>().ok())
            .is_some_and(|n| (1..=12).contains(&n) && key == format!("F{n}"))
}

/// 严格校验注册表格式；空字符串合法，表示单项清除。
pub fn validate_format(command: ShortcutCommand, value: &str) -> Result<(), ShortcutError> {
    if value.is_empty() {
        return Ok(());
    }
    let parts: Vec<_> = value.split('+').collect();
    let Some(key) = parts.last() else {
        return Err(ShortcutError::Format);
    };
    if !valid_key(key, command.is_global()) {
        return Err(ShortcutError::Format);
    }
    let modifiers = &parts[..parts.len() - 1];
    let mut previous = 0;
    for modifier in modifiers {
        let order = match (*modifier, command.is_global()) {
            ("Ctrl", true) | ("Primary", false) => 1,
            ("Alt", _) => 2,
            ("Shift", _) => 3,
            ("Super", true) => 4,
            _ => return Err(ShortcutError::Format),
        };
        if order <= previous {
            return Err(ShortcutError::Format);
        }
        previous = order;
    }
    if command.is_global() {
        if !modifiers
            .iter()
            .any(|m| matches!(*m, "Ctrl" | "Alt" | "Super"))
        {
            return Err(ShortcutError::Format);
        }
    } else {
        if modifiers.first() != Some(&"Primary") {
            return Err(ShortcutError::Format);
        }
    }
    // SHELL-02 §7.4：全局组合也不能截走标准编辑键。
    let primary = if command.is_global() {
        "Ctrl"
    } else {
        "Primary"
    };
    if modifiers == [primary] && matches!(*key, "C" | "X" | "V" | "A" | "Z" | "Y")
        || modifiers == [primary, "Shift"] && *key == "Z"
    {
        return Err(ShortcutError::Reserved);
    }
    Ok(())
}

/// Windows v1：校验候选与全部已确认绑定；跨作用域也不允许重复或交换。
pub fn validate_shortcut(
    settings: &DesktopSettings,
    command: ShortcutCommand,
    value: &str,
) -> Result<(), ShortcutError> {
    validate_format(command, value)?;
    if value.is_empty() {
        return Ok(());
    }
    let actual = super::super::actual_shortcut(value);
    for other in ShortcutCommand::ALL {
        let binding = settings.binding(other);
        if other != command
            && !binding.is_empty()
            && validate_format(other, binding).is_ok()
            && super::super::actual_shortcut(binding) == actual
        {
            return Err(ShortcutError::Conflict(other));
        }
    }
    Ok(())
}

/// 将一次按键捕获转换为规范组合；只更新草稿，不能自行注册或持久化。
pub fn capture_shortcut(
    command: ShortcutCommand,
    key: &str,
    control: bool,
    alt: bool,
    shift: bool,
    super_key: bool,
) -> Result<String, ShortcutError> {
    let mut parts = Vec::new();
    if control {
        parts.push(if command.is_global() {
            "Ctrl"
        } else {
            "Primary"
        });
    }
    if alt {
        parts.push("Alt");
    }
    if shift {
        parts.push("Shift");
    }
    if super_key {
        if !command.is_global() {
            return Err(ShortcutError::Format);
        }
        parts.push("Super");
    }
    parts.push(key);
    let value = parts.join("+");
    validate_format(command, &value)?;
    Ok(value)
}
