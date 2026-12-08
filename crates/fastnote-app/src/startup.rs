//! 恢复重启参数；不信任未解析的父进程编号，不把参数值写入日志。

/// ARCH-06 §8：单实例锁与数据库共用同一个本机数据目录。
pub(crate) fn data_directory() -> Option<std::path::PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .filter(|value| !value.is_empty())
        .map(|base| std::path::PathBuf::from(base).join("FastNote"))
}

#[derive(Default, Debug, Eq, PartialEq)]
pub(crate) struct Startup {
    pub hidden: bool,
    pub restored: bool,
    pub imported: bool,
    pub parent: Option<u32>,
    pub residuals: Vec<std::path::PathBuf>,
    pub readiness: Option<String>,
    /// 第二实例唤醒原实例时携带的路由令牌；具体目标由应用层映射。
    pub route: Option<String>,
}

impl Startup {
    pub(crate) fn parse(
        arguments: impl IntoIterator<Item = String>,
    ) -> Result<Self, std::io::Error> {
        let mut result = Self::default();
        for argument in arguments {
            match argument.as_str() {
                "--hidden" => result.hidden = true,
                "--restored" => result.restored = true,
                "--imported" => result.imported = true,
                _ => {
                    if let Some(route) = argument.strip_prefix("--route=") {
                        if result.route.is_some() || !fastnote_platform::is_valid_route_token(route)
                        {
                            return Err(std::io::Error::other("invalid wake route"));
                        }
                        result.route = Some(route.to_owned());
                        continue;
                    }
                    if let Some(readiness) = argument.strip_prefix("--restart-ready=") {
                        if result.readiness.is_some()
                            || !readiness.starts_with("Local\\FastNote-Restart-")
                            || readiness.len() > 100
                            || readiness.contains('\0')
                        {
                            return Err(std::io::Error::other("invalid restart readiness"));
                        }
                        result.readiness = Some(readiness.to_owned());
                        continue;
                    }
                    if let Some(path) = argument.strip_prefix("--restore-residual=") {
                        if path.is_empty() || path.contains('\0') || result.residuals.len() >= 3 {
                            return Err(std::io::Error::other("invalid restore cleanup notice"));
                        }
                        result.residuals.push(std::path::PathBuf::from(path));
                        continue;
                    }
                    if let Some(parent) = argument.strip_prefix("--wait-parent=") {
                        if result.parent.is_some() {
                            return Err(std::io::Error::other("duplicate restart parent"));
                        }
                        result.parent = Some(
                            parent
                                .parse::<u32>()
                                .ok()
                                .filter(|pid| *pid != 0)
                                .ok_or_else(|| std::io::Error::other("invalid restart parent"))?,
                        );
                    }
                }
            }
        }
        if (result.imported || result.parent.is_some() || !result.residuals.is_empty())
            && !result.restored
        {
            return Err(std::io::Error::other(
                "restart parent requires restored mode",
            ));
        }
        if result.readiness.is_some() && (!result.restored || result.parent.is_none()) {
            return Err(std::io::Error::other("readiness requires restored parent"));
        }
        if result.restored {
            result.hidden = false;
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn test_restore_is_visible_and_parent_must_be_explicit_and_valid() {
        let parse = |values: &[&str]| Startup::parse(values.iter().map(|value| value.to_string()));
        assert_eq!(
            parse(&["--restored", "--hidden", "--wait-parent=42"]).unwrap(),
            Startup {
                restored: true,
                imported: false,
                hidden: false,
                parent: Some(42),
                residuals: Vec::new(),
                readiness: None,
                route: None,
            }
        );
        for values in [
            vec!["--wait-parent=42"],
            vec!["--imported"],
            vec!["--restored", "--wait-parent=0"],
            vec!["--restored", "--wait-parent=42", "--wait-parent=43"],
            vec!["--restore-residual=fake.tmp"],
            vec!["--restored", "--restore-residual="],
        ] {
            assert!(parse(&values).is_err());
        }
        assert_eq!(
            parse(&["--restored", "--restore-residual=C:\\fake\\.fastnote-1.tmp"])
                .unwrap()
                .residuals,
            [std::path::PathBuf::from("C:\\fake\\.fastnote-1.tmp")]
        );
    }

    #[test]
    fn test_imported_restart_is_visible_and_retains_the_one_time_completion_kind() {
        let startup = Startup::parse(
            ["--restored", "--imported", "--hidden", "--wait-parent=42"]
                .into_iter()
                .map(str::to_owned),
        )
        .unwrap();
        assert!(startup.restored && startup.imported);
        assert!(!startup.hidden);
        assert_eq!(startup.parent, Some(42));
    }

    #[test]
    fn test_wake_route_is_optional_and_must_be_a_single_valid_token() {
        let parse = |values: &[&str]| Startup::parse(values.iter().map(|value| value.to_string()));
        assert_eq!(parse(&[]).unwrap().route, None);
        assert_eq!(
            parse(&["--route=today"]).unwrap().route.as_deref(),
            Some("today")
        );
        assert_eq!(
            parse(&["--hidden", "--route=plan-list_2"])
                .unwrap()
                .route
                .as_deref(),
            Some("plan-list_2")
        );
        for values in [
            vec!["--route="],
            vec!["--route=今日任务"],
            vec!["--route=today now"],
            vec!["--route=today", "--route=notes"],
        ] {
            assert!(parse(&values).is_err(), "{values:?}");
        }
    }
}
