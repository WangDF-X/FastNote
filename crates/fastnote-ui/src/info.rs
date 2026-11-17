//! D-UI-01：不解析中文摘要，使用独立片段传递显示语义。

use crate::InfoPart;

/// 构造普通辅助信息。
pub fn info_text(text: impl Into<slint::SharedString>) -> InfoPart {
    InfoPart {
        text: text.into(),
        tone: 0,
    }
}

/// 构造完成数量或进度片段。
pub fn info_success(text: impl Into<slint::SharedString>) -> InfoPart {
    InfoPart {
        text: text.into(),
        tone: 1,
    }
}

/// 构造归属或前置任务提示。
pub fn info_warning(text: impl Into<slint::SharedString>) -> InfoPart {
    InfoPart {
        text: text.into(),
        tone: 2,
    }
}

/// 构造日期未设置、越界或逾期提示；不代表业务校验失败。
pub fn info_danger(text: impl Into<slint::SharedString>) -> InfoPart {
    InfoPart {
        text: text.into(),
        tone: 3,
    }
}
