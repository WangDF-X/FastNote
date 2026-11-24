use std::path::PathBuf;

use crate::{DateTime, ImageMediaType, Utc};

use super::DataCounts;

/// DATA-03：已校验的完整交换摘要，供预览与最终结果展示。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TransferInfo {
    /// 用户选择的来源或实际导出目标；不写入日志。
    pub path: PathBuf,
    /// 独立于数据库 Schema 的交换格式版本。
    pub format_version: u32,
    /// 来源应用版本。
    pub app_version: String,
    /// 快照导出的 UTC 时刻。
    pub exported_at: DateTime<Utc>,
    /// 全部业务实体数量。
    pub counts: DataCounts,
    /// ZIP 文件条目数，包含显式目录。
    pub entries: u64,
    /// 全部实际 payload 字节数；不是进程内存估算。
    pub uncompressed_bytes: u64,
    /// 已生成/选择的归档大小；导出前为 None。
    pub archive_bytes: Option<u64>,
    /// 未知设置键只计数并忽略，不落库。
    pub ignored_settings: u64,
}

/// DIARY-01 / DATA-03：应用注入的解码器校验原图并重新生成缩略图。
///
/// 原图通过借用传给处理器，不在这个元数据对象中累计。
pub struct ImportedImage {
    /// 按真实魔数和解码结果确定的 PNG/JPEG 类型。
    pub media_type: ImageMediaType,
    /// 应用 EXIF 方向后的宽度。
    pub width: u32,
    /// 应用 EXIF 方向后的高度。
    pub height: u32,
    /// 重建的最长边 480px JPEG 缩略图。
    pub thumbnail: Vec<u8>,
}
