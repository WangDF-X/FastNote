//! THEME-01 §9.1：内置主题身份；中文名称只用于界面，不参与持久化。

use serde::{Deserialize, Serialize};

/// 九套内置主题身份。2026-12-09 增补三套中性描述的配色、移除醒目珊瑚，
/// 其余七套参考配色经同日复评不再保留。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeId {
    /// 灰白青绿（微信式灰白底 + 单一绿色主操作）。
    GrayGreen,
    /// 墨黑霓虹（抖音式深底 + 霓虹红）。
    InkNeon,
    /// 暖黄白卡（美团式暖白底 + 黄色主按钮）。
    WarmYellow,
    /// 清新薄荷。
    Mint,
    /// 商务深蓝。
    Navy,
    /// 活力琥珀。
    Amber,
    /// 灵感紫罗兰。
    Violet,
    /// 极简石墨。
    Graphite,
    /// 经典亮蓝（默认，保留现有浅色品牌主色）。
    #[default]
    ClassicBlue,
}

impl ThemeId {
    /// 界面展示顺序：新增三套在前，保留的六套置后。
    pub const ALL: [Self; 9] = [
        Self::GrayGreen,
        Self::InkNeon,
        Self::WarmYellow,
        Self::Mint,
        Self::Navy,
        Self::Amber,
        Self::Violet,
        Self::Graphite,
        Self::ClassicBlue,
    ];

    /// 稳定配置值。已移除的 `coral` 与撤下的参考配色不再解析，读取时回退默认主题。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::GrayGreen => "gray_green",
            Self::InkNeon => "ink_neon",
            Self::WarmYellow => "warm_yellow",
            Self::Mint => "mint",
            Self::Navy => "navy",
            Self::Amber => "amber",
            Self::Violet => "violet",
            Self::Graphite => "graphite",
            Self::ClassicBlue => "classic_blue",
        }
    }

    /// 仅用于界面的中文名称，不参与持久化。
    pub fn label(self) -> &'static str {
        match self {
            Self::GrayGreen => "灰白青绿",
            Self::InkNeon => "墨黑霓虹",
            Self::WarmYellow => "暖黄白卡",
            Self::Mint => "清新薄荷",
            Self::Navy => "商务深蓝",
            Self::Amber => "活力琥珀",
            Self::Violet => "灵感紫罗兰",
            Self::Graphite => "极简石墨",
            Self::ClassicBlue => "经典亮蓝",
        }
    }

    /// 严格解析配置值，不接受中文名称、RGB 或未知别名。
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "gray_green" => Some(Self::GrayGreen),
            "ink_neon" => Some(Self::InkNeon),
            "warm_yellow" => Some(Self::WarmYellow),
            "mint" => Some(Self::Mint),
            "navy" => Some(Self::Navy),
            "amber" => Some(Self::Amber),
            "violet" => Some(Self::Violet),
            "graphite" => Some(Self::Graphite),
            "classic_blue" => Some(Self::ClassicBlue),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::ThemeId;

    #[test]
    fn test_theme_id_round_trips_and_removed_values_are_rejected() {
        for value in ThemeId::ALL {
            assert_eq!(ThemeId::parse(value.as_str()), Some(value));
            assert!(!value.label().is_empty());
        }
        assert_eq!(ThemeId::default(), ThemeId::ClassicBlue);
        assert_eq!(ThemeId::ALL.len(), 9);
        for removed in ["coral", "bright_red", "crimson_black", "trust_blue"] {
            assert_eq!(ThemeId::parse(removed), None, "{removed}");
        }
    }
}
