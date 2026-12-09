mod autostart;
mod caption;
mod clipboard;
mod data_dialog;
mod data_files;
mod dialog;
mod error;
mod hotkey;
mod instance;
mod links;
mod monitors;
mod notifications;
mod resources;
mod restart;
mod theme;
mod tray;
mod window;

pub use autostart::{
    autostart_available, autostart_command, autostart_status, repair_autostart, restore_autostart,
    set_autostart, AutostartStatus, RepairOutcome,
};
pub use caption::configure_custom_caption;
pub use clipboard::copy_path_text;
pub use data_dialog::{pick_backup_directory, pick_backup_file, pick_fnzip_file, save_fnzip_file};
pub use data_files::{open_data_directory, open_text_document};
pub use dialog::pick_image_file;
pub use error::PlatformError;
pub use hotkey::WindowsHotkey;
pub use instance::{
    is_valid_route_token, start_instance, InstanceGuard, InstanceMessage, InstanceStart,
};
pub use links::{open_notification_settings, open_web_link};
pub use monitors::{monitor_at_point, monitors};
pub use notifications::WindowsNotifier;
pub use resources::{
    process_resources, uptime_milliseconds, window_belongs_to_process, ProcessResources,
};
pub use restart::{wait_for_parent_exit, wait_for_restore_parent, RestoreReadiness};
pub use theme::{system_theme_is_dark, WindowsThemeMonitor};
pub use tray::{install_event_handlers, WindowsTray};
pub use window::{
    capture_frameless_geometry, capture_geometry, configure_ball_window, configure_menu_window,
    cursor_position, set_window_big_icon, NativeWindowHandle,
};
