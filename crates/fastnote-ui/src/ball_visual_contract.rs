//! SET-02 §3.3：球体动效/底色源码契约；不创建窗口，不代替用户视觉和交互验收。

const BALL: &str = include_str!("../ui/floating-ball.slint");

#[test]
fn test_ball_idle_fades_once_for_600ms_and_interaction_restores_opacity_immediately() {
    let compact = BALL.split_whitespace().collect::<String>();
    assert!(compact
        .contains("privateproperty<bool>idle-dimming:root.idle&&!root.hovered&&!root.pressed;"));
    assert!(compact.contains("opacity:root.idle-dimming?root.idle-opacity:1;"));
    let animation = compact
        .split_once("animateopacity{")
        .unwrap()
        .1
        .split_once('}')
        .unwrap()
        .0;
    assert!(animation.contains("duration:root.idle-dimming?600ms:0ms;"));
    assert!(animation.contains("easing:ease-in-out;"));
    assert!(animation.contains("iteration-count:1;"));
    assert!(!animation.contains("delay:"));
    assert_eq!(BALL.matches("animate opacity").count(), 1);
    let idle = include_str!("../../fastnote-app/src/desktop/ball/idle.rs");
    assert!(idle.contains("TimerMode::SingleShot, Duration::from_secs(3)"));
    let interaction = idle
        .split_once("fn ball_interacted(")
        .unwrap()
        .1
        .split_once("fn reset_ball_interaction(")
        .unwrap()
        .0;
    assert!(interaction.contains("self.ball_idle_timer.stop();"));
    assert!(interaction.contains("self.ball.set_idle(false);"));
}

#[test]
fn test_ball_and_settings_preview_share_theme_accent_without_recoloring_the_logo() {
    let face = BALL
        .split_once("ball-face := Rectangle {")
        .unwrap()
        .1
        .split_once("ball-touch := TouchArea {")
        .unwrap()
        .0;
    let settings = include_str!("../ui/components/general-settings.slint");
    let preview = settings
        .split_once("title: \"悬浮球\"")
        .unwrap()
        .1
        .split_once("size-slider := SettingSlider {")
        .unwrap()
        .0;
    for source in [face, preview] {
        assert!(source.contains("background: ShellPalette.accent;"));
        assert!(source.contains("source: ShellPalette.brand-icon-small;"));
        assert!(!source.contains("colorize:"));
    }
    assert!(preview.contains("opacity: opacity-slider.draft-value / 100;"));
    assert!(!preview.contains("animate opacity"));
}
