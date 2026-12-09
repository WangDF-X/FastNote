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
fn test_ball_reveals_in_200ms_and_conceals_in_150ms_before_hiding() {
    let compact = BALL.split_whitespace().collect::<String>();
    assert!(compact.contains("in-outproperty<float>reveal:1;"));
    assert!(compact.contains("inproperty<int>reveal-mode:1;"));
    assert!(compact.contains("reveal-layer:=Rectangle{"));
    assert!(compact.contains("opacity:root.reveal;"));
    let animation = compact
        .split_once("animatereveal{")
        .unwrap()
        .1
        .split_once('}')
        .unwrap()
        .0;
    assert!(animation.contains("duration:root.reveal-mode==0?0ms:root.reveal-mode==2?150ms:200ms;"));
    assert!(animation.contains("easing:ease-in-out;"));
    let app = include_str!("../../fastnote-app/src/desktop/ball.rs");
    assert!(app.contains("const BALL_FADE_OUT: Duration = Duration::from_millis(150);"));
    assert!(app.contains("self.ball.set_reveal_mode(0);"));
    assert!(app.contains("ball.set_reveal_mode(1);"));
    assert!(app.contains("self.ball.set_reveal_mode(2);"));
    assert!(app.contains("self.ball.set_reveal(0.0);"));
    assert!(app.contains("ball.set_reveal(1.0);"));
    assert!(app.contains("TimerMode::SingleShot, BALL_FADE_OUT"));
    assert!(app.contains("BALL_REVEAL_TICK"));
    assert!(app.contains("self.ball_fading_out.get()"));
    let presentation = include_str!("../../fastnote-app/src/desktop/presentation/mod.rs");
    assert!(presentation.contains("self.hide_ball_window()?;"));
}

#[test]
fn test_ball_and_settings_preview_use_the_second_theme_swatch_without_recoloring_the_logo() {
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
        // SET-02 §3.3：球体与设置预览都使用主题色卡的第二个颜色 primary-container。
        assert!(source.contains("background: ShellPalette.primary-container;"));
        assert!(!source.contains("background: ShellPalette.background;"));
        assert!(!source.contains("background: ShellPalette.accent;"));
        assert!(source.contains("source: ShellPalette.brand-icon-small;"));
        assert!(!source.contains("colorize:"));
    }
    assert!(preview.contains("opacity: opacity-slider.draft-value / 100;"));
    assert!(!preview.contains("animate opacity"));
}
