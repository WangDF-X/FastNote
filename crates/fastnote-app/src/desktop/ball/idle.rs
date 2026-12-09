use std::time::Duration;

use slint::{ComponentHandle, TimerMode};

use crate::desktop::runtime::Runtime;

fn may_idle(hovered: bool, pressed: bool, visible: bool) -> bool {
    visible && !hovered && !pressed
}

impl Runtime {
    pub(in crate::desktop) fn ball_interacted(&self) {
        self.ball_idle_timer.stop();
        self.ball.set_idle(false);
    }

    /// 隐藏/恢复边界清理上一个原生窗口留下的 hover/grab，不移动实际鼠标。
    pub(in crate::desktop) fn reset_ball_interaction(&self) {
        self.ball_interacted();
        // SET-02 §3.3：Slint hide 释放原生窗口，但不会清空存活 TouchArea 的输入状态。
        // 通过运行时的输入清理事件同时释放 hover 与 grab，避免恢复后永久保持 100%。
        if let Err(error) = self
            .ball
            .window()
            .dispatch_event_with_result(slint::platform::WindowEvent::PointerExited)
        {
            tracing::warn!(phase = "ball_input_reset", error_kind = ?error);
        }
    }

    /// SET-02 §3.3：一次性 3 秒计时，无轮询，不延长主窗热缓存。
    pub(in crate::desktop) fn start_ball_idle(&self) {
        if self.ball_fading_out.get() || !self.ball.window().is_visible() {
            self.ball_idle_timer.stop();
            return;
        }
        let target = self.ball.as_weak();
        self.ball_idle_timer
            .start(TimerMode::SingleShot, Duration::from_secs(3), move || {
                if let Some(ball) = target.upgrade() {
                    if may_idle(
                        ball.get_hovered(),
                        ball.get_pressed(),
                        ball.window().is_visible(),
                    ) {
                        ball.set_idle(true);
                    }
                }
            });
    }

    pub(in crate::desktop) fn ball_hover_changed(&self, hovered: bool) {
        self.ball_interacted();
        // 隐藏时的输入清理也会产生 hover=false；不能因此重新启动后台计时。
        if !hovered && !self.ball_fading_out.get() && self.ball.window().is_visible() {
            self.start_ball_idle();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn test_only_visible_unhovered_and_unpressed_ball_can_become_idle() {
        for visible in [false, true] {
            for hovered in [false, true] {
                for pressed in [false, true] {
                    assert_eq!(
                        may_idle(hovered, pressed, visible),
                        (hovered, pressed, visible) == (false, false, true)
                    );
                }
            }
        }
    }
}
