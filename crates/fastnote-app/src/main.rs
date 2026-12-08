mod clock;
mod controller;
mod desktop;
mod journal;
mod logging;
mod notes;
mod reminders;
mod routing;
mod startup;
mod tasks;
mod update_version;

use fastnote_platform::{InstanceGuard, InstanceStart};

/// 单实例判定结果；在初始化日志前完成，唤醒成功的第二实例不再写日志。
enum Claim {
    Primary(Option<InstanceGuard>),
    HandedOver,
    Unresponsive,
    Unavailable(&'static str),
}

fn claim_instance(route: Option<&str>) -> Claim {
    let Some(directory) = startup::data_directory() else {
        return Claim::Unavailable("data_directory");
    };
    match fastnote_platform::start_instance(&directory, route) {
        Ok(InstanceStart::Primary(guard)) => Claim::Primary(Some(guard)),
        Ok(InstanceStart::HandedOver) => Claim::HandedOver,
        Ok(InstanceStart::Unresponsive) => Claim::Unresponsive,
        Err(error) => Claim::Unavailable(error.diagnostic_kind()),
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let options = startup::Startup::parse(std::env::args().skip(1))?;
    if let Some(parent) = options.parent {
        if let Some(readiness) = &options.readiness {
            fastnote_platform::wait_for_restore_parent(parent, readiness)?;
        } else {
            fastnote_platform::wait_for_parent_exit(parent)?;
        }
    }
    // ARCH-01 §3.3：单实例检查先于日志、配置与数据库；未知路由令牌只唤醒主窗口。
    let route = options
        .route
        .as_deref()
        .filter(|token| routing::wake_action(token).is_some());
    let claim = claim_instance(route);
    if matches!(claim, Claim::HandedOver) {
        // 已有实例确认收到唤醒；本进程不打开数据库，退出码 0。
        std::process::exit(0);
    }
    let _logs = logging::start();
    let instance = match claim {
        Claim::Primary(guard) => {
            if let Some(reason) = guard.as_ref().and_then(InstanceGuard::degraded_reason) {
                tracing::warn!(
                    phase = "single_instance",
                    reason,
                    "single instance protection is degraded"
                );
            }
            guard
        }
        Claim::Unresponsive => {
            tracing::error!(
                phase = "single_instance",
                "another instance holds the lock but did not answer the wake request"
            );
            std::process::exit(1);
        }
        Claim::Unavailable(kind) => {
            // 单实例是保护性能力；不可用时继续启动，避免应用完全无法使用。
            tracing::warn!(
                phase = "single_instance",
                kind,
                "single instance protection unavailable; starting without it"
            );
            None
        }
        Claim::HandedOver => unreachable!("handed over launches exit before logging"),
    };
    desktop::run(options, instance)
}
