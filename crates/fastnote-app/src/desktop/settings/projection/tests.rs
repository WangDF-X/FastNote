use super::*;
use fastnote_core::ThemeMode;

#[test]
fn test_sort_indices_keep_the_existing_visual_order_and_do_not_use_requested_values() {
    let session = SettingsSession::default();
    let mut settings = DesktopSettings::default();
    for (sort, expected) in [
        (TodaySort::Priority, 0),
        (TodaySort::DueDate, 1),
        (TodaySort::CreatedDescending, 2),
    ] {
        settings.apply(&DesktopSetting::TodaySort(sort));
        assert_eq!(
            field(
                &session,
                &settings,
                DesktopSetting::TodaySort(TodaySort::Priority)
            )
            .number,
            expected
        );
    }
}

#[test]
fn test_theme_style_field_reads_projected_identity_and_keeps_mode_independent() {
    let mut session = SettingsSession::default();
    let mut settings = DesktopSettings::default();
    assert_eq!(
        field(
            &session,
            &settings,
            DesktopSetting::ThemeId(ThemeId::ClassicBlue)
        )
        .text
        .as_str(),
        "classic_blue"
    );
    settings.apply(&DesktopSetting::ThemeId(ThemeId::Amber));
    settings.apply(&DesktopSetting::Theme(ThemeMode::Dark));
    let theme_id = field(
        &session,
        &settings,
        DesktopSetting::ThemeId(ThemeId::ClassicBlue),
    );
    assert_eq!(theme_id.text.as_str(), "amber");
    assert!(!theme_id.busy);
    session.flow.begin(
        1,
        &[DesktopSetting::ThemeId(ThemeId::Mint)],
        "appearance.theme_id",
    );
    assert!(
        field(
            &session,
            &settings,
            DesktopSetting::ThemeId(ThemeId::ClassicBlue)
        )
        .busy
    );
    assert!(
        !field(
            &session,
            &settings,
            DesktopSetting::Theme(ThemeMode::System)
        )
        .busy
    );
}

#[test]
fn test_busy_and_inline_failure_are_scoped_to_one_field_and_only_its_dependent_reset() {
    let mut session = SettingsSession::default();
    let settings = DesktopSettings::default();
    session.flow.begin(
        1,
        &[DesktopSetting::BallOpacity(30)],
        "appearance.ball_opacity",
    );
    assert!(field(&session, &settings, DesktopSetting::BallOpacity(90)).busy);
    assert!(
        !field(
            &session,
            &settings,
            DesktopSetting::TodaySort(TodaySort::Priority)
        )
        .busy
    );
    assert!(
        reset_field(
            &session,
            DesktopSettings::appearance_defaults(),
            "appearance.defaults"
        )
        .busy
    );
    assert!(!reset_field(&session, DesktopSettings::task_defaults(), "tasks.defaults").busy);
    assert!(session
        .flow
        .fail(1, "appearance.ball_opacity", "假保存失败".to_owned()));
    let opacity = field(&session, &settings, DesktopSetting::BallOpacity(30));
    assert!(!opacity.busy);
    assert_eq!(opacity.number, 90);
    assert_eq!(opacity.error.as_str(), "假保存失败");
    assert!(field(&session, &settings, DesktopSetting::BallSize(96))
        .error
        .is_empty());
}
