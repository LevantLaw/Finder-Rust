//! 任务、剪贴板、冲突与文件操作。

use crate::logic::drop::DropAction;
use contracts::{
    ConflictAction, FileEntry, TaskConflictOverride, TaskKind, TaskSnapshot, TaskStatus,
};
use std::collections::HashMap;

/// 拖拽载荷：`source_dir` 为 `Some` 表示应用内拖拽，`None` 表示外部拖入。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DragPaths {
    pub paths: Vec<String>,
    pub source_dir: Option<String>,
}

/// 任务面板上的单项动作。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskActionKind {
    Pause,
    Resume,
    Cancel,
    Retry,
    Undo,
}

/// 只认最新一次结果的异步通道槽位。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OpSlot {
    TaskPoll,
    BatchPreview,
    Tags,
    ExternalDrop,
    Session,
    DirectoryPrefs,
    /// 主页数据加载。
    Home,
    /// 主页搜索框防抖搜索。
    HomeSearch,
    /// 系统菜单入口（打开链接、访达显示、终端、快速查看）。
    SystemOpen,
    /// 投送页暂存区与 LocalSend 状态。
    Delivery,
    /// 投送页接收请求轮询。
    DeliveryIncoming,
    /// 网络页局域网发现。
    NetworkDiscover,
    /// 网络页挂载地址解析。
    NetworkMount,
    /// 网络页位置列表。
    NetworkLocations,
    /// SFTP 列目录。
    Sftp,
    /// SFTP 读取远程文件。
    SftpRead,
    /// 工具页磁盘列表。
    Disk,
    /// 工具页照片元数据、封面与分析。
    Photo,
    /// 工具页插件列表与执行。
    Plugins,
    /// 迁移状态。
    Migration,
    /// 启动时读取桥接能力。
    Bridge,
    /// 关于页的版本更新检查与下载。
    Update,
}

/// 任务面板当前可用的操作按钮。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TaskButtons {
    pub pause: bool,
    pub resume: bool,
    pub cancel: bool,
    pub retry: bool,
    pub undo: bool,
}

/// 任务完成比例，0 到 1；总数未知时返回 0，不除零。
pub fn task_progress(task: &TaskSnapshot) -> f32 {
    if task.total == 0 {
        return 0.0;
    }
    let mut done = task.completed as f32;
    if task.files_total > 0 {
        done += (task.files_done as f32 / task.files_total as f32).clamp(0.0, 1.0);
    }
    (done / task.total as f32).clamp(0.0, 1.0)
}

/// 按任务状态决定可用按钮。
pub fn task_actions(task: &TaskSnapshot) -> TaskButtons {
    let mut buttons = TaskButtons {
        undo: task.can_undo,
        ..TaskButtons::default()
    };
    match task.status {
        TaskStatus::Queued => buttons.cancel = true,
        TaskStatus::Running => {
            buttons.pause = true;
            buttons.cancel = true;
        }
        TaskStatus::Paused => {
            buttons.resume = true;
            buttons.cancel = true;
        }
        TaskStatus::Failed => buttons.retry = true,
        TaskStatus::Completed | TaskStatus::Cancelled | TaskStatus::Undone => {}
    }
    buttons
}

/// 任务种类对应的文案 key（转调 `logic::task`）。
pub fn task_kind_label(kind: TaskKind) -> &'static str {
    crate::logic::task::task_kind_label_key(match kind {
        TaskKind::Copy => crate::logic::task::TaskKind::Copy,
        TaskKind::Move => crate::logic::task::TaskKind::Move,
        TaskKind::Trash => crate::logic::task::TaskKind::Trash,
    })
}

/// 任务状态对应的文案 key（转调 `logic::task`）。
pub fn task_status_label(status: TaskStatus) -> &'static str {
    crate::logic::task::task_status_label_key(match status {
        TaskStatus::Queued => crate::logic::task::TaskStatus::Queued,
        TaskStatus::Running => crate::logic::task::TaskStatus::Running,
        TaskStatus::Paused => crate::logic::task::TaskStatus::Paused,
        TaskStatus::Completed => crate::logic::task::TaskStatus::Completed,
        TaskStatus::Cancelled => crate::logic::task::TaskStatus::Cancelled,
        TaskStatus::Failed => crate::logic::task::TaskStatus::Failed,
        TaskStatus::Undone => crate::logic::task::TaskStatus::Undone,
    })
}

/// 一次性文件操作的种类，随 `OpFinished` 回到界面线程。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpKind {
    CreateFolder,
    CreateFile,
    Rename,
    Delete,
    PutBack,
    EmptyTrash,
    Paste,
    BatchExecute,
    BatchUndo,
    UndoLast,
    RedoLast,
    Tags,
    Rating,
    /// 右键菜单里直接调系统服务（访达显示、终端、打开方式、复制文件引用、AirDrop）。
    ShellAction,
    /// 批量重命名预设的保存/删除结果。
    BatchPreset,
    /// 会话快照写回（防抖，失败只提示）。
    SessionSave,
    /// 目录偏好的读取或保存。
    DirectoryPrefs,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipMode {
    Copy,
    Cut,
}

/// 文件剪贴板：应用内的复制/剪切路径列表；系统剪贴板由界面层另行写入。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileClipboard {
    pub paths: Vec<String>,
    pub mode: ClipMode,
    pub source_pool: usize,
}

impl Default for FileClipboard {
    fn default() -> Self {
        Self {
            paths: Vec::new(),
            mode: ClipMode::Copy,
            source_pool: 0,
        }
    }
}

impl FileClipboard {
    pub fn set(&mut self, paths: Vec<String>, mode: ClipMode, source_pool: usize) {
        self.paths = paths;
        self.mode = mode;
        self.source_pool = source_pool;
    }

    pub fn is_empty(&self) -> bool {
        self.paths.is_empty()
    }

    pub fn is_cut(&self, path: &str) -> bool {
        self.mode == ClipMode::Cut && self.paths.iter().any(|item| item == path)
    }

    pub fn clear(&mut self) {
        self.paths.clear();
        self.mode = ClipMode::Copy;
    }

    /// 粘贴完成后去掉已成功的路径；全部完成则清空剪贴板。
    pub fn finish_paste(&mut self, completed: &[String]) {
        self.paths.retain(|path| !completed.contains(path));
        if self.paths.is_empty() {
            self.clear();
        }
    }

    /// 源目录刷新后去掉已不存在的路径；全部失效则清空剪贴板。
    pub fn retain_existing(&mut self, exists: impl Fn(&str) -> bool) {
        self.paths.retain(|path| exists(path));
        if self.paths.is_empty() {
            self.clear();
        }
    }
}

/// 右键菜单当前作用的目标。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContextTarget {
    pub pool: usize,
    pub path: Option<String>,
    pub is_dir: bool,
}

/// 冲突对话框里单个冲突项的选择，映射到服务层的 `ConflictAction`。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConflictChoice {
    Skip,
    KeepBoth,
    Replace,
    ReplaceOlder,
}

impl ConflictChoice {
    pub const ALL: [ConflictChoice; 4] = [
        ConflictChoice::Skip,
        ConflictChoice::KeepBoth,
        ConflictChoice::Replace,
        ConflictChoice::ReplaceOlder,
    ];

    pub fn to_action(self) -> ConflictAction {
        match self {
            ConflictChoice::Skip => ConflictAction::Skip,
            ConflictChoice::KeepBoth => ConflictAction::KeepBoth,
            ConflictChoice::Replace => ConflictAction::Replace,
            ConflictChoice::ReplaceOlder => ConflictAction::ReplaceOlder,
        }
    }

    pub fn from_action(action: ConflictAction) -> Self {
        match action {
            ConflictAction::Skip => ConflictChoice::Skip,
            ConflictAction::KeepBoth => ConflictChoice::KeepBoth,
            ConflictAction::Replace => ConflictChoice::Replace,
            ConflictAction::ReplaceOlder => ConflictChoice::ReplaceOlder,
        }
    }

    pub fn label_key(self) -> &'static str {
        match self {
            ConflictChoice::Skip => "conflict.Skip",
            ConflictChoice::KeepBoth => "conflict.KeepBoth",
            ConflictChoice::Replace => "conflict.Replace",
            ConflictChoice::ReplaceOlder => "conflict.ReplaceOlder",
        }
    }
}

/// 把冲突列表与逐项选择映射成任务入队所需的覆盖项；缺少的选择按保留两者处理。
pub fn conflict_overrides(
    conflicts: &[String],
    choices: &[ConflictChoice],
) -> Vec<TaskConflictOverride> {
    conflicts
        .iter()
        .enumerate()
        .map(|(index, source)| TaskConflictOverride {
            source: source.clone(),
            action: choices
                .get(index)
                .copied()
                .unwrap_or(ConflictChoice::KeepBoth)
                .to_action(),
        })
        .collect()
}

/// 勾了「应用到剩余项」时，把第 `index` 项的选择复制到其余所有项。
pub fn apply_choice_to_rest(choices: &mut [ConflictChoice], index: usize, apply: bool) {
    if !apply || index >= choices.len() {
        return;
    }
    let choice = choices[index];
    for slot in choices.iter_mut().skip(index + 1) {
        *slot = choice;
    }
}

/// 右键菜单、快捷键与工具栏共用的文件动作；全部经 `apply_file_action` 执行。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileAction {
    Copy,
    Cut,
    Paste,
    NewFolder,
    Rename(Option<String>),
    Delete,
    DeletePermanent,
    PutBack,
    EmptyTrash,
    Undo,
    Redo,
    BatchRename,
    ToggleTag { paths: Vec<String>, tag_id: String },
    SetRating { paths: Vec<String>, stars: u8 },
    NewTag,
    EditTags { paths: Vec<String> },
}

/// 当前唯一打开的模态对话框。
#[derive(Debug, Clone)]
pub enum ActiveDialog {
    NewFolder {
        parent: String,
    },
    Rename {
        pool: usize,
        paths: Vec<String>,
    },
    Confirm {
        title_key: String,
        body: String,
        confirm_key: String,
        danger: bool,
        action: FileAction,
    },
    Conflict {
        dest_dir: String,
        sources: Vec<String>,
        conflicts: Vec<String>,
        /// 与 `conflicts` 一一对应的逐项选择。
        choices: Vec<ConflictChoice>,
        /// 勾选后修改某项时把选择套到后面的项。
        apply_to_remaining: bool,
        mode: ClipMode,
    },
    BatchRename {
        pool: usize,
        entries: Vec<FileEntry>,
        rules: Vec<crate::logic::batch_rename::BatchRenameRule>,
        options: crate::logic::batch_rename::BatchRenameOptions,
        excluded_paths: Vec<String>,
        manual_names: HashMap<String, String>,
        preview: Option<contracts::BatchRenamePlan>,
        preview_error: Option<String>,
        presets: Vec<contracts::BatchRenamePreset>,
        preview_op: u64,
        /// 防抖截止时间（`ui.elapsed()` 口径）；None 表示没有待发预览。
        preview_due: Option<std::time::Duration>,
        selected_rule: usize,
        preset_name: String,
        presets_loaded: bool,
        undo_available: bool,
        /// 新加规则后把焦点放进该规则的首个输入框。
        focus_rule: Option<usize>,
    },
    TagEditor {
        paths: Vec<String>,
    },
    NewTag {
        name: String,
    },
    FolderAccess {
        paths: Vec<String>,
        dest_dir: String,
        denied: Vec<String>,
        /// 授权确认后重试拖放时沿用的修饰键覆盖动作。
        force: Option<DropAction>,
    },
    /// LocalSend 发送：输入地址与端口，确认后连接并发送。
    LocalSend {
        paths: Vec<String>,
        address: String,
        port: String,
        error: Option<String>,
    },
}

impl ActiveDialog {
    /// CPUI 对话框注册 key。
    pub fn key(&self) -> &'static str {
        match self {
            ActiveDialog::NewFolder { .. } => "new-folder",
            ActiveDialog::Rename { .. } => "rename",
            ActiveDialog::Confirm { .. } => "confirm",
            ActiveDialog::Conflict { .. } => "conflict",
            ActiveDialog::BatchRename { .. } => "batch-rename",
            ActiveDialog::TagEditor { .. } => "tag-editor",
            ActiveDialog::NewTag { .. } => "new-tag",
            ActiveDialog::FolderAccess { .. } => "folder-access",
            ActiveDialog::LocalSend { .. } => "localsend",
        }
    }
}

/// 各对话框的输入草稿与错误提示。
#[derive(Debug, Clone, Default)]
pub struct DialogBuffers {
    pub new_folder: String,
    pub rename: String,
    pub error: Option<String>,
    /// 首帧把焦点放进输入框并选中文件名主干。
    pub focus_pending: bool,
}

impl DialogBuffers {
    pub fn clear(&mut self) {
        self.new_folder.clear();
        self.rename.clear();
        self.error = None;
        self.focus_pending = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clipboard_finish_paste_keeps_failed_paths() {
        let mut clipboard = FileClipboard::default();
        clipboard.set(vec!["/a".to_owned(), "/b".to_owned()], ClipMode::Cut, 0);
        clipboard.finish_paste(&["/a".to_owned()]);
        assert_eq!(clipboard.paths, vec!["/b".to_owned()]);
        assert_eq!(clipboard.mode, ClipMode::Cut);
        clipboard.finish_paste(&["/b".to_owned()]);
        assert!(clipboard.is_empty());
        assert_eq!(clipboard.mode, ClipMode::Copy);
    }

    #[test]
    fn clipboard_retain_existing_clears_when_all_gone() {
        let mut clipboard = FileClipboard::default();
        clipboard.set(vec!["/a".to_owned(), "/b".to_owned()], ClipMode::Cut, 1);
        clipboard.retain_existing(|path| path == "/b");
        assert_eq!(clipboard.paths, vec!["/b".to_owned()]);
        assert!(clipboard.is_cut("/b"));
        clipboard.retain_existing(|_| false);
        assert!(clipboard.is_empty());
        assert_eq!(clipboard.mode, ClipMode::Copy);
    }

    #[test]
    fn conflict_choice_maps_to_contract_action() {
        assert_eq!(ConflictChoice::Skip.to_action(), ConflictAction::Skip);
        assert_eq!(
            ConflictChoice::KeepBoth.to_action(),
            ConflictAction::KeepBoth
        );
        assert_eq!(ConflictChoice::Replace.to_action(), ConflictAction::Replace);
        assert_eq!(
            ConflictChoice::ReplaceOlder.to_action(),
            ConflictAction::ReplaceOlder
        );
        for choice in ConflictChoice::ALL {
            assert_eq!(ConflictChoice::from_action(choice.to_action()), choice);
        }
    }

    #[test]
    fn conflict_overrides_follow_each_choice() {
        let conflicts = vec!["/a".to_owned(), "/b".to_owned(), "/c".to_owned()];
        let choices = vec![
            ConflictChoice::Replace,
            ConflictChoice::Skip,
            ConflictChoice::KeepBoth,
        ];
        let overrides = conflict_overrides(&conflicts, &choices);
        assert_eq!(
            overrides,
            vec![
                TaskConflictOverride {
                    source: "/a".into(),
                    action: ConflictAction::Replace,
                },
                TaskConflictOverride {
                    source: "/b".into(),
                    action: ConflictAction::Skip,
                },
                TaskConflictOverride {
                    source: "/c".into(),
                    action: ConflictAction::KeepBoth,
                },
            ]
        );
    }

    #[test]
    fn conflict_overrides_default_missing_choices_to_keep_both() {
        let conflicts = vec!["/a".to_owned(), "/b".to_owned()];
        let overrides = conflict_overrides(&conflicts, &[ConflictChoice::Replace]);
        assert_eq!(overrides[0].action, ConflictAction::Replace);
        assert_eq!(overrides[1].action, ConflictAction::KeepBoth);
    }

    #[test]
    fn apply_choice_to_rest_only_changes_later_items() {
        let mut choices = vec![
            ConflictChoice::Skip,
            ConflictChoice::Skip,
            ConflictChoice::Skip,
            ConflictChoice::Skip,
        ];
        choices[1] = ConflictChoice::Replace;
        apply_choice_to_rest(&mut choices, 1, true);
        assert_eq!(
            choices,
            vec![
                ConflictChoice::Skip,
                ConflictChoice::Replace,
                ConflictChoice::Replace,
                ConflictChoice::Replace,
            ]
        );
        // 未勾选时不扩散。
        let mut untouched = vec![ConflictChoice::Skip, ConflictChoice::Skip];
        untouched[0] = ConflictChoice::ReplaceOlder;
        apply_choice_to_rest(&mut untouched, 0, false);
        assert_eq!(untouched[1], ConflictChoice::Skip);
    }

    fn snapshot(status: TaskStatus, total: u32, completed: u32, can_undo: bool) -> TaskSnapshot {
        TaskSnapshot {
            id: "t".into(),
            kind: TaskKind::Copy,
            status,
            total,
            completed,
            skipped: 0,
            failed: 0,
            can_undo,
            dest_dir: None,
            failures: Vec::new(),
            completed_paths: Vec::new(),
            created_at_ms: 0,
            files_done: 0,
            files_total: 0,
        }
    }

    #[test]
    fn task_progress_handles_zero_total() {
        assert_eq!(
            task_progress(&snapshot(TaskStatus::Running, 0, 0, false)),
            0.0
        );
        assert_eq!(
            task_progress(&snapshot(TaskStatus::Running, 4, 1, false)),
            0.25
        );
        assert_eq!(
            task_progress(&snapshot(TaskStatus::Running, 4, 9, false)),
            1.0
        );
    }

    #[test]
    fn task_actions_follow_status() {
        let running = task_actions(&snapshot(TaskStatus::Running, 2, 0, false));
        assert!(
            running.pause && running.cancel && !running.resume && !running.retry && !running.undo
        );
        let paused = task_actions(&snapshot(TaskStatus::Paused, 2, 0, false));
        assert!(paused.resume && paused.cancel && !paused.pause);
        let queued = task_actions(&snapshot(TaskStatus::Queued, 2, 0, false));
        assert!(queued.cancel && !queued.pause && !queued.resume);
        let failed = task_actions(&snapshot(TaskStatus::Failed, 2, 0, false));
        assert!(failed.retry && !failed.cancel);
        let completed = task_actions(&snapshot(TaskStatus::Completed, 2, 2, false));
        assert!(
            !completed.pause
                && !completed.resume
                && !completed.cancel
                && !completed.retry
                && !completed.undo
        );
        let undoable = task_actions(&snapshot(TaskStatus::Completed, 2, 2, true));
        assert!(undoable.undo && !undoable.pause);
    }
}
