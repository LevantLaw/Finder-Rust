use serde::{Deserialize, Serialize};
use specta::Type;

use crate::AppError;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SearchRequest {
    pub query: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub options: Option<SearchOptions>,
}

/// 搜索范围与过滤设置，对应 `HideSystemFiles` / `HideDotFiles` /
/// `HideDotFolders` / `SearchPinyinEnabled` / 内容索引开关。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", default)]
pub struct SearchOptions {
    pub hide_system_files: bool,
    pub hide_dot_files: bool,
    pub hide_dot_folders: bool,
    pub use_pinyin: bool,
    pub search_content: bool,
}

impl Default for SearchOptions {
    fn default() -> Self {
        Self {
            hide_system_files: true,
            hide_dot_files: true,
            hide_dot_folders: true,
            use_pinyin: true,
            search_content: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SearchHit {
    pub path: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snippet: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SearchStatus {
    pub indexed: u32,
    pub roots: Vec<String>,
    pub scanning: bool,
}

/// 流式搜索结果快照：索引补全过程中可多次返回，`done` 表示该请求已结束。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SearchStreamEvent {
    pub hits: Vec<SearchHit>,
    pub status: SearchStatus,
    pub has_more: bool,
    pub done: bool,
}

/// 本地搜索索引：按目录增量扫描（mtime/大小未变则跳过），支持自动监听、
/// 文件名/拼音/内容检索与流式快照。
pub trait SearchIndex: Send + Sync {
    fn index_directory(&self, root: &str) -> Result<SearchStatus, AppError>;
    fn search(&self, request: &SearchRequest) -> Result<Vec<SearchHit>, AppError>;
    fn status(&self) -> Result<SearchStatus, AppError>;
    fn clear(&self) -> Result<(), AppError>;

    /// 重新索引单个文件（例如照片 AI 分析结果写入后刷新搜索内容）。
    fn reindex_path(&self, _path: &str) -> Result<(), AppError> {
        Ok(())
    }

    /// 流式搜索：先返回已有索引结果，目录补全过程中继续推送快照，最后 `done=true`。
    fn search_stream(
        &self,
        request: &SearchRequest,
        request_id: &str,
        emit: &mut dyn FnMut(SearchStreamEvent),
    ) -> Result<(), AppError> {
        let _ = request_id;
        let hits = self.search(request)?;
        let limit = request.limit.unwrap_or(500) as usize;
        let has_more = hits.len() >= limit && limit > 0;
        let status = self.status()?;
        emit(SearchStreamEvent {
            hits,
            status,
            has_more,
            done: true,
        });
        Ok(())
    }

    /// 取消进行中的流式搜索。
    fn cancel_search(&self, _request_id: &str) {}
}
