//! ARCH-06 §8：第二实例 `--route=` 令牌到既有导航动作的固定映射。
//!
//! 令牌只接受固定 ASCII 名称，未知令牌不猜测目标，按「仅唤醒主窗口」处理。

const ROUTES: &[(&str, &str)] = &[
    ("today", "今日任务"),
    ("calendar", "日历"),
    ("notes", "小记"),
    ("journal", "日记"),
    ("plans", "计划板"),
    ("settings", "设置"),
];

/// 令牌对应的导航动作；未知令牌返回 `None`。
pub(crate) fn wake_action(token: &str) -> Option<String> {
    ROUTES
        .iter()
        .find(|(name, _)| *name == token)
        .map(|(_, label)| format!("navigate:{label}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::routing::parse_action;

    #[test]
    fn test_known_tokens_map_to_existing_navigation_actions() {
        for (token, label) in ROUTES {
            let action = wake_action(token).expect(token);
            assert_eq!(action, format!("navigate:{label}"));
            assert!(parse_action(&action).is_ok(), "{action}");
        }
    }

    #[test]
    fn test_unknown_tokens_do_not_guess_a_destination() {
        for token in ["", "today ", "TODAY", "plan-detail", "今日任务"] {
            assert_eq!(wake_action(token), None, "{token:?}");
        }
    }
}
