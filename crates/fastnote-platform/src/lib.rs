//! Platform integrations for FastNote.

mod events;
#[cfg(windows)]
mod windows;

pub use events::{EntryAction, NativeEvent};
#[cfg(windows)]
pub use windows::{
    autostart_available, autostart_command, autostart_status, capture_frameless_geometry,
    capture_geometry, configure_ball_window, configure_custom_caption, configure_menu_window,
    copy_path_text, cursor_position, install_event_handlers, is_valid_route_token,
    monitor_at_point, monitors, open_data_directory, open_notification_settings,
    open_text_document, open_web_link, pick_backup_directory, pick_backup_file, pick_fnzip_file,
    pick_image_file, process_resources, repair_autostart, restore_autostart, save_fnzip_file,
    set_autostart, set_window_big_icon, start_instance, system_theme_is_dark, uptime_milliseconds,
    wait_for_parent_exit, wait_for_restore_parent, window_belongs_to_process, AutostartStatus,
    InstanceGuard, InstanceMessage, InstanceStart, NativeWindowHandle, PlatformError,
    ProcessResources, RepairOutcome, RestoreReadiness, WindowsHotkey, WindowsNotifier,
    WindowsThemeMonitor, WindowsTray,
};
