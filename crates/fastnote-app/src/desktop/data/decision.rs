//! 只消费当前明确确认的一次性许可；迟到/错误回调不能清除其它决策或恢复源。

use super::{state::DataSession, DataOperation};

impl DataSession {
    pub(super) fn register_decision(&mut self, token: String, operation: Option<DataOperation>) {
        self.permission = None;
        self.decision = Some((token, operation));
    }

    pub(super) fn resolve_decision(&mut self, command: &str, confirmed: bool) -> Option<u64> {
        if self.decision.as_ref().map(|(token, _)| token.as_str()) != Some(command) {
            return None;
        }
        if confirmed {
            self.permission = Some(command.to_owned());
            return None;
        }
        self.permission = None;
        let operation = self.decision.take().and_then(|(_, operation)| operation);
        if let Some(preparation) = operation.as_ref().and_then(DataOperation::preparation) {
            if self.prepared.as_ref().map(|(id, _)| *id) == Some(preparation) {
                return self.prepared.take().map(|(id, _)| id);
            }
            if self.transfer.as_ref().map(|preview| preview.id) == Some(preparation) {
                return self.transfer.take().map(|preview| preview.id);
            }
        }
        None
    }

    fn permitted(&self, token: &str) -> bool {
        self.permission.as_deref() == Some(token)
            && self
                .decision
                .as_ref()
                .map(|(expected, _)| expected.as_str())
                == Some(token)
    }

    pub(super) fn take_data_operation(&mut self, token: &str) -> Option<DataOperation> {
        if !self.permitted(token) || token == "data:cancel-quit" {
            return None;
        }
        self.permission.take();
        self.decision.take().and_then(|(_, operation)| operation)
    }

    pub(super) fn take_quit_permission(&mut self) -> bool {
        if !self.permitted("data:cancel-quit") {
            return false;
        }
        self.permission.take();
        self.decision.take();
        true
    }
}

#[cfg(test)]
mod tests {
    use fastnote_core::data::{BackupInfo, BackupKind, DataCounts};

    use super::*;

    fn prepared_info() -> BackupInfo {
        BackupInfo {
            path: "C:\\fake\\backup.fnsbackup".into(),
            created_at: "2026-11-24T10:00:00Z".parse().unwrap(),
            app_version: "0.1.0".to_owned(),
            schema_version: 6,
            data_revision: 1,
            kind: BackupKind::Manual,
            bytes: 4096,
            counts: DataCounts::default(),
        }
    }

    #[test]
    fn test_confirmation_requires_the_matching_decision_and_is_consumed_once() {
        let token = "data:confirm:manual:1";
        let mut session = DataSession::default();
        session.register_decision(
            token.to_owned(),
            Some(DataOperation::ManualBackup("C:\\fake".into())),
        );
        assert!(session.take_data_operation(token).is_none());
        session.resolve_decision("data:confirm:manual:0", true);
        assert!(session.permission.is_none());
        assert!(session.decision.is_some());
        session.resolve_decision(token, true);
        assert!(session
            .take_data_operation("data:confirm:manual:0")
            .is_none());
        assert!(session.decision.is_some());
        assert!(matches!(
            session.take_data_operation(token),
            Some(DataOperation::ManualBackup(_))
        ));
        assert!(session.take_data_operation(token).is_none());
        session.resolve_decision(token, true);
        assert!(session.permission.is_none());
    }

    #[test]
    fn test_old_confirmation_or_cancellation_does_not_clear_a_newer_decision() {
        let mut session = DataSession::default();
        session.register_decision(
            "data:confirm:manual:1".to_owned(),
            Some(DataOperation::Routine),
        );
        session.resolve_decision("data:confirm:manual:1", true);
        session.register_decision(
            "data:confirm:manual:2".to_owned(),
            Some(DataOperation::ManualBackup("C:\\fake".into())),
        );
        assert!(session.permission.is_none());
        session.resolve_decision("data:confirm:manual:1", true);
        session.resolve_decision("data:confirm:manual:1", false);
        assert!(session.permission.is_none());
        assert_eq!(
            session.decision.as_ref().unwrap().0,
            "data:confirm:manual:2"
        );
        session.resolve_decision("data:confirm:manual:2", false);
        assert!(session.decision.is_none());
    }

    #[test]
    fn test_canceling_restore_discards_only_the_matching_prepared_source() {
        let mut session = DataSession {
            prepared: Some((7, prepared_info())),
            ..Default::default()
        };
        session.register_decision(
            "data:confirm:restore:7".to_owned(),
            Some(DataOperation::Restore { preparation: 7 }),
        );
        assert_eq!(
            session.resolve_decision("data:confirm:restore:6", false),
            None
        );
        assert!(session.prepared.is_some());
        assert_eq!(
            session.resolve_decision("data:confirm:restore:7", false),
            Some(7)
        );
        assert!(session.prepared.is_none() && session.decision.is_none());
        session.prepared = Some((8, prepared_info()));
        session.register_decision(
            "data:confirm:restore:7".to_owned(),
            Some(DataOperation::Restore { preparation: 7 }),
        );
        assert_eq!(
            session.resolve_decision("data:confirm:restore:7", false),
            None
        );
        assert_eq!(session.prepared.as_ref().unwrap().0, 8);
    }

    #[test]
    fn test_cancel_and_quit_cannot_be_authorized_by_an_unrelated_or_replayed_callback() {
        let mut session = DataSession::default();
        session.resolve_decision("data:cancel-quit", true);
        assert!(!session.take_quit_permission());
        session.register_decision("data:cancel-quit".to_owned(), None);
        session.resolve_decision("data:cancel-quit", true);
        assert!(session.take_data_operation("data:cancel-quit").is_none());
        assert!(session.take_quit_permission());
        assert!(!session.take_quit_permission());
        session.register_decision("data:cancel-quit".to_owned(), None);
        session.resolve_decision("data:cancel-quit", false);
        assert!(!session.take_quit_permission());
    }

    #[test]
    fn test_transfer_confirmation_is_single_use_and_cancel_discards_only_its_preview() {
        use crate::desktop::data::TransferPreview;
        use fastnote_core::data::TransferInfo;
        let info = TransferInfo {
            path: "C:\\fake\\data.fnzip".into(),
            format_version: 1,
            app_version: "0.1.0".into(),
            exported_at: "2026-11-24T10:00:00Z".parse().unwrap(),
            counts: Default::default(),
            entries: 9,
            uncompressed_bytes: 100,
            archive_bytes: Some(200),
            ignored_settings: 0,
        };
        for importing in [false, true] {
            let mut session = DataSession {
                transfer: Some(TransferPreview {
                    id: 7,
                    info: info.clone(),
                    importing,
                }),
                ..Default::default()
            };
            let operation = if importing {
                DataOperation::Import { preparation: 7 }
            } else {
                DataOperation::Export { preparation: 7 }
            };
            let token = "data:confirm:transfer:7";
            session.register_decision(token.into(), Some(operation.clone()));
            assert!(session.take_data_operation(token).is_none());
            assert_eq!(
                session.resolve_decision("data:confirm:transfer:6", false),
                None
            );
            assert!(session.transfer.is_some());
            session.resolve_decision(token, true);
            assert_eq!(
                session.take_data_operation(token).unwrap().preparation(),
                Some(7)
            );
            assert!(session.take_data_operation(token).is_none());
            session.register_decision(token.into(), Some(operation));
            assert_eq!(session.resolve_decision(token, false), Some(7));
            assert!(session.transfer.is_none());
        }
    }
}
