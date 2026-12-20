//! 搜索状态与动作。

use super::*;

/// 搜索浮层状态：输入、范围、选项、流式结果与请求编号。
#[derive(Debug, Clone)]
pub struct SearchState {
    pub open: bool,
    pub scope: crate::logic::search_model::SearchScope,
    pub query: String,
    pub options: crate::logic::search_model::SearchOptions,
    pub custom_folders: Vec<String>,
    pub hits: Vec<crate::logic::search_model::SearchHit>,
    pub active: usize,
    pub status: Option<contracts::SearchStatus>,
    pub has_more: bool,
    pub loading: bool,
    pub error: Option<String>,
    /// 进行中的请求编号；完成后清空，取消接口因此只对仍在运行的请求调用。
    pub request_id: String,
    pub indexing: bool,
    pub preview_target: Option<PreviewTarget>,
    /// 搜索设置是否已读取完成；全局索引只在读到自定义目录后触发一次。
    pub config_loaded: bool,
}

impl Default for SearchState {
    fn default() -> Self {
        Self {
            open: false,
            scope: crate::logic::search_model::SearchScope::Current,
            query: String::new(),
            options: crate::logic::search_model::SearchOptions::default(),
            custom_folders: Vec::new(),
            hits: Vec::new(),
            active: 0,
            status: None,
            has_more: false,
            loading: false,
            error: None,
            request_id: String::new(),
            indexing: false,
            preview_target: None,
            config_loaded: false,
        }
    }
}

/// 搜索浮层渲染时记录的动作；渲染闭包不直接改应用状态。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SearchAction {
    /// 输入文本变化，需要重置 120ms 防抖。
    QueryChanged,
    /// 搜索范围切换（当前目录 / 全部位置）。
    ScopeChanged,
    /// 五个过滤选项之一变化。
    OptionsChanged,
    /// 方向键上下移动活动项。
    MoveActive(isize),
    /// 鼠标悬停把活动项设为该扁平下标。
    SetActive(usize),
    /// 回车或点击打开当前活动命中。
    Activate,
    /// 「建立索引」按钮。
    Index,
    /// 关闭浮层（取消搜索）。
    Close,
}
