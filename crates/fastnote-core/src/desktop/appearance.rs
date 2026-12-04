/// SET-02 §3.7：全局信息密度，不改变窗口尺寸或页面结构。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum DisplayDensity {
    /// 默认舒适密度。
    #[default]
    Comfortable,
    /// 紧凑行高、字号和内边距。
    Compact,
}

impl DisplayDensity {
    /// ARCH-04 登记的持久化值。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Comfortable => "comfortable",
            Self::Compact => "compact",
        }
    }

    /// 严格解析；未知值的降级由设置仓储处理。
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "comfortable" => Some(Self::Comfortable),
            "compact" => Some(Self::Compact),
            _ => None,
        }
    }
}

/// SET-02 §3.3：48–96px，且只能落在 4px 步长网格上。
pub fn is_valid_ball_size(value: u32) -> bool {
    (48..=96).contains(&value) && (value - 48).is_multiple_of(4)
}

/// SET-02 §3.3：30%–100%，且只能落在 5% 步长网格上。
pub fn is_valid_ball_opacity(value: u32) -> bool {
    (30..=100).contains(&value) && (value - 30).is_multiple_of(5)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_density_only_accepts_registered_values() {
        for density in [DisplayDensity::Comfortable, DisplayDensity::Compact] {
            assert_eq!(DisplayDensity::parse(density.as_str()), Some(density));
        }
        assert_eq!(DisplayDensity::parse("dense"), None);
    }

    #[test]
    fn test_ball_values_reject_out_of_range_and_off_grid_values() {
        for value in 0..=120 {
            assert_eq!(
                is_valid_ball_size(value),
                (48..=96).step_by(4).any(|n| n == value)
            );
            assert_eq!(
                is_valid_ball_opacity(value),
                (30..=100).step_by(5).any(|n| n == value)
            );
        }
        assert!(!is_valid_ball_size(u32::MAX));
        assert!(!is_valid_ball_opacity(u32::MAX));
    }
}
