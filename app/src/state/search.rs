//! 搜索状态与动作。

/// 搜索浮层状态：输入、选项、流式结果与请求编号。
#[derive(Debug, Clone, Default)]
pub struct SearchState {
    pub open: bool,
    pub query: String,
    pub options: crate::logic::search_model::SearchOptions,
    pub hits: Vec<crate::logic::search_model::SearchHit>,
    pub active: usize,
    pub has_more: bool,
    pub loading: bool,
    pub error: Option<String>,
    /// 进行中的请求编号；完成后清空，取消接口因此只对仍在运行的请求调用。
    pub request_id: String,
}

/// 搜索浮层渲染时记录的动作；渲染闭包不直接改应用状态。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SearchAction {
    /// 输入文本变化，需要重置 120ms 防抖。
    QueryChanged,
    /// 五个过滤选项之一变化。
    OptionsChanged,
    /// 方向键上下移动活动项。
    MoveActive(isize),
    /// 鼠标悬停把活动项设为该扁平下标。
    SetActive(usize),
    /// 回车或点击打开当前活动命中。
    Activate,
    /// 关闭浮层（取消搜索）。
    Close,
}
