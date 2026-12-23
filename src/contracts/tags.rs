use serde::{Deserialize, Serialize};

use crate::AppError;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tag {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
}

/// 嵌套收藏夹节点：既是分组（`path` 为空）也可以指向一个目录。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FavoriteFolder {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<String>,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    pub sort: i32,
}

/// 标签、评级与嵌套收藏夹存储。
pub trait TagStore: Send + Sync {
    fn list_tags(&self) -> Result<Vec<Tag>, AppError>;
    /// 按使用情况排序的标签：用得最多的在前，次数相同则最近使用的在前。
    fn list_tags_by_usage(&self) -> Result<Vec<Tag>, AppError>;
    fn create_tag(&self, name: &str, color: Option<String>) -> Result<Tag, AppError>;
    fn delete_tag(&self, id: &str) -> Result<(), AppError>;
    fn tags_for(&self, path: &str) -> Result<Vec<Tag>, AppError>;
    fn set_tags(&self, path: &str, tag_ids: &[String]) -> Result<(), AppError>;
    fn paths_for_tag(&self, tag_id: &str) -> Result<Vec<String>, AppError>;
    /// 星级 0 表示清除评级，范围 0..=5。
    fn set_rating(&self, path: &str, stars: u8) -> Result<(), AppError>;
    fn rating_for(&self, path: &str) -> Result<u8, AppError>;
    fn list_folders(&self) -> Result<Vec<FavoriteFolder>, AppError>;
    fn save_folder(&self, folder: FavoriteFolder) -> Result<(), AppError>;
    fn delete_folder(&self, id: &str) -> Result<(), AppError>;
    /// 复制或移动路径关联的标签与评级：`copy` 为真时保留源路径。
    fn transfer_path(&self, source: &str, target: &str, copy: bool) -> Result<(), AppError>;
    /// 删除路径关联的标签与评级。
    fn delete_path(&self, path: &str) -> Result<(), AppError>;
}
