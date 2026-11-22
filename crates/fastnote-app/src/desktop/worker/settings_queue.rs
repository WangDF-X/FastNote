use std::collections::VecDeque;

use super::Command;

fn single_key(command: &Command) -> Option<&'static str> {
    match command {
        Command::SettingsSave {
            changes,
            coalesce: true,
            ..
        } if changes.len() == 1 => Some(changes[0].key()),
        _ => None,
    }
}

/// 尚未进入平台调用/事务的连续单键意图只提交最新值；普通命令及批量事务是屏障。
pub(super) fn coalesce(
    mut command: Command,
    pending: &mut VecDeque<Command>,
) -> (Command, Vec<u64>) {
    let Some(key) = single_key(&command) else {
        return (command, Vec::new());
    };
    let mut skipped = Vec::new();
    loop {
        let index = pending
            .iter()
            .take_while(|command| single_key(command).is_some())
            .position(|command| single_key(command) == Some(key));
        let Some(index) = index else {
            break;
        };
        let Some(replacement) = pending.remove(index) else {
            break;
        };
        if let Command::SettingsSave { id, .. } = &command {
            skipped.push(*id);
        }
        command = replacement;
    }
    (command, skipped)
}

#[cfg(test)]
mod tests {
    use super::*;
    use fastnote_core::DesktopSetting;

    fn setting(id: u64, size: u32) -> Command {
        Command::SettingsSave {
            id,
            changes: vec![DesktopSetting::BallSize(size)],
            coalesce: true,
        }
    }

    #[test]
    fn test_only_latest_unstarted_same_key_is_submitted() {
        let mut pending = VecDeque::from([setting(2, 56), setting(3, 96)]);
        let (command, skipped) = coalesce(setting(1, 52), &mut pending);
        assert_eq!(skipped, [1, 2]);
        assert!(matches!(command, Command::SettingsSave { id: 3, .. }));
        assert!(pending.is_empty());
    }

    #[test]
    fn test_normal_commands_and_platform_or_batch_writes_are_barriers() {
        for barrier in [
            Command::Reload,
            Command::SettingsSave {
                id: 9,
                changes: vec![DesktopSetting::BallSize(60)],
                coalesce: false,
            },
            Command::SettingsSave {
                id: 9,
                changes: vec![
                    DesktopSetting::BallSize(60),
                    DesktopSetting::BallOpacity(90),
                ],
                coalesce: true,
            },
        ] {
            let mut pending = VecDeque::from([barrier, setting(2, 96)]);
            let (command, skipped) = coalesce(setting(1, 52), &mut pending);
            assert!(skipped.is_empty());
            assert!(matches!(command, Command::SettingsSave { id: 1, .. }));
            assert_eq!(pending.len(), 2);
        }
    }

    #[test]
    fn test_independent_keys_are_preserved_during_coalescing() {
        let mut pending = VecDeque::from([
            Command::SettingsSave {
                id: 2,
                changes: vec![DesktopSetting::BallOpacity(30)],
                coalesce: true,
            },
            setting(3, 96),
        ]);
        let (_, skipped) = coalesce(setting(1, 52), &mut pending);
        assert_eq!(skipped, [1]);
        assert!(matches!(
            pending.front(),
            Some(Command::SettingsSave { id: 2, .. })
        ));
    }
}
