//! 网络位置、SFTP 表单与动作。

use contracts::{
    MountInfo, NetworkLocation, NetworkMountAddress, NetworkServer, RemoteServiceType,
    SftpConnectionRequest, SftpEntry,
};

/// SFTP 端口必须在 1 到 65535 之间。
pub fn parse_sftp_port(raw: &str) -> Option<u16> {
    raw.trim().parse::<u16>().ok().filter(|port| *port >= 1)
}

/// 远程服务类型的展示标签。
pub fn service_label(service: RemoteServiceType) -> &'static str {
    match service {
        RemoteServiceType::Sftp => "SFTP",
        RemoteServiceType::Smb => "SMB",
        RemoteServiceType::WebDav => "WebDAV",
    }
}

/// 发现结果里非 SFTP 服务对应的挂载地址：SMB 填 `smb://host/share`，WebDAV 填 `webdav://host:port`。
pub fn mount_address_for_server(server: &NetworkServer) -> String {
    match server.service {
        RemoteServiceType::Smb => format!("smb://{}/share", server.host),
        RemoteServiceType::WebDav => format!("webdav://{}:{}", server.host, server.port),
        RemoteServiceType::Sftp => format!("sftp://{}:{}", server.host, server.port),
    }
}

/// SFTP 远程路径的上级目录；根目录与空路径返回自身。
pub fn sftp_parent_dir(path: &str) -> String {
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() {
        return "/".to_owned();
    }
    match trimmed.rsplit_once('/') {
        Some(("", _)) => "/".to_owned(),
        Some((parent, _)) => parent.to_owned(),
        None => ".".to_owned(),
    }
}

/// 把 SFTP 表单与可信指纹构造成连接请求；空字段转 None。
pub fn sftp_request_from_form(
    form: &SftpForm,
    fingerprint: Option<String>,
) -> SftpConnectionRequest {
    fn non_empty(value: &str) -> Option<String> {
        let trimmed = value.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_owned())
        }
    }
    SftpConnectionRequest {
        host: form.host.trim().to_owned(),
        port: parse_sftp_port(&form.port).unwrap_or(22),
        username: form.username.trim().to_owned(),
        password: non_empty(&form.password),
        private_key_path: non_empty(&form.key_path),
        key_passphrase: non_empty(&form.passphrase),
        host_key_fingerprint: fingerprint.and_then(|value| non_empty(&value)),
    }
}

/// 网络页页签。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NetworkTab {
    Discover,
    Mount,
    Locations,
    Sftp,
}

/// SFTP 连接表单草稿；密码与口令只在内存，不写入设置、会话或日志。
#[derive(Debug, Clone)]
pub struct SftpForm {
    pub host: String,
    pub port: String,
    pub username: String,
    pub password: String,
    pub key_path: String,
    pub passphrase: String,
    pub trusted_fingerprint: String,
}

impl Default for SftpForm {
    fn default() -> Self {
        Self {
            host: String::new(),
            port: "22".to_owned(),
            username: String::new(),
            password: String::new(),
            key_path: String::new(),
            passphrase: String::new(),
            trusted_fingerprint: String::new(),
        }
    }
}

/// 正在编辑的远程文本文件。
#[derive(Debug, Clone)]
pub struct SftpEdit {
    pub path: String,
    pub text: String,
    pub original: String,
}

/// 网络页状态；应用级缓存，多个窗口共用。
#[derive(Debug, Clone)]
pub struct NetworkState {
    pub tab: NetworkTab,
    pub servers: Vec<NetworkServer>,
    pub discovering: bool,
    pub mount_input: String,
    pub parsed: Option<NetworkMountAddress>,
    pub parse_error: Option<String>,
    pub locations: Vec<NetworkLocation>,
    pub location_name: String,
    pub mounts: Vec<MountInfo>,
    pub sftp_form: SftpForm,
    pub sftp_request: Option<SftpConnectionRequest>,
    pub sftp_cwd: String,
    pub sftp_entries: Vec<SftpEntry>,
    pub sftp_editing: Option<SftpEdit>,
    pub fingerprint_notice: Option<String>,
    pub busy: bool,
    pub error: Option<String>,
    pub notice: Option<String>,
    pub op_id: u64,
    /// 正在读取、等待打开编辑器的远程文件路径。
    pub pending_edit_path: Option<String>,
    /// 侧栏卸载按钮弹出的确认框目标。
    pub unmount_confirm: Option<MountInfo>,
}

impl Default for NetworkState {
    fn default() -> Self {
        Self {
            tab: NetworkTab::Discover,
            servers: Vec::new(),
            discovering: false,
            mount_input: String::new(),
            parsed: None,
            parse_error: None,
            locations: Vec::new(),
            location_name: String::new(),
            mounts: Vec::new(),
            sftp_form: SftpForm::default(),
            sftp_request: None,
            sftp_cwd: String::new(),
            sftp_entries: Vec::new(),
            sftp_editing: None,
            fingerprint_notice: None,
            busy: false,
            error: None,
            notice: None,
            op_id: 0,
            pending_edit_path: None,
            unmount_confirm: None,
        }
    }
}

/// 网络页交互动作：渲染闭包只记录，服务调用与状态变化在 `handle_network_action` / `pump` 里做。
#[derive(Debug, Clone)]
pub enum NetworkAction {
    SetTab(NetworkTab),
    Close,
    Discover,
    MountInputChanged,
    Mount,
    SaveLocation,
    DeleteLocation(String),
    UseLocation(String),
    /// 发现列表里点「连接」或「挂载」：SFTP 预填主机端口并切到 SFTP 页签，其它服务填挂载地址。
    UseServer(NetworkServer),
    RequestUnmount(MountInfo),
    ConfirmUnmount,
    CancelUnmount,
    RefreshMounts,
    RefreshLocations,
    OpenMount(String),
    GetFingerprint,
    TrustConnect,
    SftpOpenDir(String),
    SftpParent,
    SftpOpenFile(String),
    SftpCloseEditor,
    SftpSave,
    Disconnect,
    ChooseKey,
    Refresh,
}
