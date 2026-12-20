use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SandboxStatus {
    pub restricted: bool,
    #[serde(default)]
    pub authorized_roots: Vec<String>,
    #[serde(default)]
    pub unavailable_roots: Vec<String>,
    #[serde(default)]
    pub restore_error: Option<String>,
}
