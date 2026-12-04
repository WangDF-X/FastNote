//! SET-03 / NOTE-02：全局新建小记的独立捕获窗口，不能为了它创建主窗。

mod actions;
mod connect;
mod lifetime;
mod projection;
mod replies;

use fastnote_ui::QuickCaptureWindow;

pub(super) struct CaptureSession {
    window: QuickCaptureWindow,
    pending: Option<u64>,
    exit_after: Option<CaptureExit>,
    failure: Option<String>,
    saved: bool,
}

#[derive(Clone, Copy)]
enum CaptureExit {
    Requested(bool),
    Forced,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum CloseCapture {
    Close,
    Confirm,
    Wait,
}

fn close_plan(content: &str, pending: bool, saved: bool) -> CloseCapture {
    if pending {
        CloseCapture::Wait
    } else if saved || content.trim().is_empty() {
        CloseCapture::Close
    } else {
        CloseCapture::Confirm
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn test_empty_capture_closes_without_writing_and_nonempty_needs_three_way_choice() {
        assert_eq!(close_plan(" \n", false, false), CloseCapture::Close);
        assert_eq!(close_plan("假内容", false, false), CloseCapture::Confirm);
        assert_eq!(close_plan("假内容", true, false), CloseCapture::Wait);
        assert_eq!(close_plan("", true, false), CloseCapture::Wait);
        assert_eq!(
            close_plan("已保存的假内容", false, true),
            CloseCapture::Close
        );
    }
}
