use serde::{Deserialize, Serialize};
use specta::Type;

use crate::IconDescriptor;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum SidebarSectionKind {
    Favorites,
    Locations,
    Tags,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum SidebarItemKind {
    Workbench,
    Trash,
    Home,
    Folder,
    Volume,
    Network,
    Tag,
    Settings,
}

/// 侧栏条目。`label` 对内建条目是本地化 key（如 `sidebar.workbench`），
/// 对卷与用户目录是文件系统里的名称。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SidebarItem {
    pub id: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    pub kind: SidebarItemKind,
    pub icon: IconDescriptor,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SidebarSection {
    pub id: String,
    pub kind: SidebarSectionKind,
    pub items: Vec<SidebarItem>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SidebarSnapshot {
    pub sections: Vec<SidebarSection>,
}

/// 侧栏数据来源。实现放在领域 crate，`src-tauri` 只通过这个契约调用。
pub trait SidebarProvider: Send + Sync {
    fn snapshot(&self) -> SidebarSnapshot;
}
