//! 窗口/入口的纯数据与屏幕范围规则（SHELL-01 §5、ARCH-06 §10）。

mod appearance;
mod ball_geometry;
mod geometry;
mod hotkey;
mod settings;
mod shortcuts;
mod types;

pub use appearance::{is_valid_ball_opacity, is_valid_ball_size, DisplayDensity};
pub use ball_geometry::{restore_ball, snap_ball};
pub use geometry::restore_main;
pub use hotkey::is_valid_hotkey;
pub use settings::{CloseBehavior, DesktopSetting, DesktopSettings, EntryMode, ThemeId, ThemeMode};
pub use shortcuts::{
    actual_shortcut, capture_shortcut, is_valid_shortcut, resolve_shortcut, shortcut_label,
    validate_shortcut, ShortcutCommand, ShortcutError,
};
pub use types::{BallPosition, LogicalRect, Monitor, ResolvedGeometry, WindowGeometry};
