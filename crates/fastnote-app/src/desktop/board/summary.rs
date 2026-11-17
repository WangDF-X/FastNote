use fastnote_core::NaiveDate;
use fastnote_ui::{info_danger, info_text, InfoPart};

/// 只有真实日期之间使用区间分隔；缺少的可选端点独立显示红色提示。
pub(super) fn date_parts(start: Option<NaiveDate>, end: Option<NaiveDate>) -> Vec<InfoPart> {
    match (start, end) {
        (Some(start), Some(end)) => vec![info_text(format!("{start} ~ {end}"))],
        (Some(start), None) => vec![info_text(start.to_string()), info_danger("未设结束日期")],
        (None, Some(end)) => vec![info_danger("未设开始日期"), info_text(end.to_string())],
        (None, None) => vec![info_danger("未设日期")],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_optional_date_endpoints_have_independent_risk_tones() {
        let start = "2026-11-17".parse().unwrap();
        let end = "2027-01-02".parse().unwrap();
        assert_eq!(date_parts(None, None), vec![info_danger("未设日期")]);
        assert_eq!(
            date_parts(Some(start), None),
            vec![info_text("2026-11-17"), info_danger("未设结束日期")]
        );
        assert_eq!(
            date_parts(None, Some(end)),
            vec![info_danger("未设开始日期"), info_text("2027-01-02")]
        );
        assert_eq!(
            date_parts(Some(start), Some(end)),
            vec![info_text("2026-11-17 ~ 2027-01-02")]
        );
    }
}
