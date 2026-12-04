use std::rc::Rc;

use fastnote_core::{NoteCommandResult, NoteError};
use fastnote_store::NoteStoreError;
use fastnote_ui::{storage_message, ToastKind};

use crate::desktop::runtime::Runtime;

fn save_error(error: Option<&NoteStoreError>) -> String {
    if let Some(error) = error.and_then(NoteStoreError::storage_error) {
        return format!(
            "{}\n草稿已保留，请重试。\n日志 ID：{}",
            storage_message(error.code()),
            error.log_id()
        );
    }
    match error.and_then(NoteStoreError::domain_error) {
        Some(NoteError::Empty) => "请输入小记正文。",
        Some(NoteError::TooLong) => "小记不能超过 20,000 字符，草稿已保留。",
        Some(NoteError::Conflict | NoteError::NameExists) => {
            "小记创建发生冲突，草稿已保留，请重试。"
        }
        _ => "小记保存失败，草稿已保留，请重试。",
    }
    .to_owned()
}

impl Runtime {
    pub(in crate::desktop) fn capture_reply(
        self: &Rc<Self>,
        id: u64,
        result: &Result<NoteCommandResult, NoteStoreError>,
    ) -> bool {
        let matched = self
            .capture
            .borrow()
            .as_ref()
            .is_some_and(|capture| capture.pending == Some(id));
        if !matched {
            return false;
        }
        let succeeded = result.as_ref().is_ok_and(|result| result.detail.is_some());
        if let Some(capture) = self.capture.borrow_mut().as_mut() {
            capture.pending = None;
            capture.window.set_busy(false);
        }
        if succeeded {
            if let Some(capture) = self.capture.borrow_mut().as_mut() {
                capture.saved = true;
                capture.failure = None;
                capture.window.set_saved(true);
            }
            self.close_capture();
            self.load_notes();
            self.notice(ToastKind::Success, "小记已保存。");
        } else {
            self.capture_save_failed(save_error(result.as_ref().err()));
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_capture_failure_keeps_safe_chinese_and_the_storage_log_id_without_source_details() {
        let error = NoteStoreError::Storage(std::io::Error::other("fake-private-source").into());
        let message = save_error(Some(&error));
        assert!(message.contains(error.storage_error().unwrap().log_id()));
        assert!(message.contains("草稿已保留"));
        assert!(!message.contains("fake-private-source"));
        for domain in [
            NoteError::Empty,
            NoteError::TooLong,
            NoteError::NameExists,
            NoteError::Conflict,
            NoteError::NotFound,
        ] {
            let error = NoteStoreError::Domain(domain);
            assert!(!save_error(Some(&error)).contains("E_NOTE_"));
        }
        assert!(save_error(None).contains("请重试"));
    }
}
