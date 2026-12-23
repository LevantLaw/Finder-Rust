use serde::{Deserialize, Serialize};

use crate::{AppError, FileEntry};

/// 默认每页条数。
pub const DEFAULT_PAGE_SIZE: u32 = 500;

/// 流式加载时每批枚举的条目数，默认 256 条。
pub const DEFAULT_STREAM_BATCH_SIZE: u32 = 256;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListDirRequest {
    pub path: String,
    #[serde(default)]
    pub include_hidden: bool,
    /// 分页偏移，0 表示第一页。
    #[serde(default)]
    pub offset: u32,
    /// 每页条数；不传时用 [`DEFAULT_PAGE_SIZE`]。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
    /// 长任务标识，用于取消。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListDirResponse {
    pub path: String,
    pub entries: Vec<FileEntry>,
    /// 过滤隐藏文件后的总条数。
    pub total: u32,
    /// 下一页偏移；没有更多时为 `None`。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_offset: Option<u32>,
}

/// 流式目录加载的一批增量条目；`total` 是截至本批已产出的条目数，最终批次为目录总数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListDirBatch {
    pub path: String,
    pub entries: Vec<FileEntry>,
    pub total: u32,
    pub is_final: bool,
}

/// 目录枚举能力。实现放在领域 crate，界面层只通过这个契约调用。
pub trait DirectoryListing: Send + Sync {
    fn list_dir(&self, request: &ListDirRequest) -> Result<ListDirResponse, AppError>;

    /// 分批产出目录条目；回调返回 `false` 表示消费端已关闭，应尽快停止。
    fn stream_dir(
        &self,
        request: &ListDirRequest,
        emit: &mut dyn FnMut(ListDirBatch) -> bool,
    ) -> Result<(), AppError> {
        let response = self.list_dir(request)?;
        emit(ListDirBatch {
            path: response.path,
            entries: response.entries,
            total: response.total,
            is_final: true,
        });
        Ok(())
    }

    /// 按绝对路径读取单个条目（含图标分类）；路径不存在或不可读时返回 \`None\`。
    fn entry_for_path(&self, path: &str) -> Option<FileEntry> {
        let _ = path;
        None
    }
}

/// 长任务取消：按 `requestId` 登记与查询取消状态。
pub trait Cancellation: Send + Sync {
    fn cancel(&self, request_id: &str);
    fn is_cancelled(&self, request_id: &str) -> bool;
    fn clear(&self, request_id: &str);
}
