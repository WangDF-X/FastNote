//! Slint-based user interface for FastNote.

slint::include_modules!();

mod calendar;
mod data;
mod desktop;
mod feedback;
mod info;
mod shell;
mod shortcuts;
mod theme;
mod today;

#[cfg(test)]
mod ball_visual_contract;
#[cfg(test)]
mod board_contract;
#[cfg(test)]
mod hotkey_contract;
#[cfg(test)]
mod note_save_contract;
#[cfg(test)]
mod settings_contract;
#[cfg(test)]
mod settings_layout_contract;
#[cfg(test)]
mod settings_ui_contract;
#[cfg(test)]
mod size_contract;
#[cfg(test)]
mod task_visual_contract;
#[cfg(test)]
mod theme_skin_contract;

pub use calendar::{cell_preview, day_sections, CellPreview};
pub use data::{
    backup_kind_label, backup_summary, data_counts_label, data_error_message, data_phase_label,
    data_size, database_size_level, disk_space_level, managed_backup_detail, transfer_summary,
};
pub use desktop::storage_message;
pub use feedback::banner::{BannerAction, BannerKind, BannerRequest, BannerSet};
pub use feedback::dialog::{
    DialogFocus, DialogKind, DialogOutcome, DialogQueue, DialogRequest, OpenOutcome, Resolution,
    CANCEL_LABEL,
};
pub use feedback::toast::{
    PushOutcome, ToastAction, ToastItem, ToastKind, ToastQueue, ToastRequest, DEDUP_WINDOW_MS,
    MAX_VISIBLE_TOASTS,
};
pub use info::{info_danger, info_success, info_text, info_warning};
pub use shell::{run, NavigationIssue, RetainedFeedback, ShellHandle, ShellUpdate, ShellView};
pub use shortcuts::shortcut_key;
pub use theme::{apply_entry_theme, apply_theme, theme_options};
pub use today::{
    task_context_label, task_datetime_seed, task_error_message, task_row_data, task_status_index,
    TaskDateTimeSeed, TodayPresenter,
};
