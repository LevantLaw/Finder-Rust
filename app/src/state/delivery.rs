//! 投送与 LocalSend 状态、动作与校验辅助。

use contracts::{FileDeliveryEntry, LocalSendDevice, LocalSendIncomingRequest, LocalSendStatus};

/// LocalSend 设置与启停动作种类，供 `pump` 分支与 Toast 文案匹配。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocalSendActionKind {
    SetEnabled,
    SetAlias,
    SetDir,
    Start,
    Stop,
}

/// 系统目录选择的用途；`FolderChosen` 到达后只执行对应动作。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChooseFolderPurpose {
    LocalSendReceiveDir,
    IncomingDir,
    SftpKey,
    /// 设置通用页沙盒区块的「选择文件夹…」。
    Sandbox,
    /// 预留用途：未识别的用途在结果到达后只刷新沙盒状态。
    StartPath,
    SearchFolder,
    DropFolderAccess,
    HomeAddFolder,
    DefaultStartPath,
}

/// 投送页打开期间接收请求的轮询间隔。
pub const INCOMING_POLL_INTERVAL: std::time::Duration = std::time::Duration::from_millis(1000);

/// 是否到达下一次接收请求轮询时间：从未轮询（`None`）时立即到期。
pub fn due_incoming_poll(now: std::time::Duration, due: Option<std::time::Duration>) -> bool {
    match due {
        None => true,
        Some(at) => now >= at,
    }
}

/// 把发送路径输入框按逗号或换行切分并去空白。
pub fn split_send_paths(raw: &str) -> Vec<String> {
    raw.split([',', '\n', '\r'])
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(str::to_owned)
        .collect()
}

/// LocalSend 端口：空串用默认 53317，非数字或 0 返回 None。
pub fn parse_localsend_port(raw: &str) -> Option<u16> {
    let text = raw.trim();
    if text.is_empty() {
        return Some(53317);
    }
    text.parse::<u16>().ok().filter(|port| *port != 0)
}

/// 投送页页签。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeliveryTab {
    Staging,
    LocalSend,
}

/// 投送页状态；应用级缓存，多个窗口共用。
#[derive(Debug, Clone)]
pub struct DeliveryState {
    pub tab: DeliveryTab,
    pub staging: Vec<FileDeliveryEntry>,
    pub status: Option<LocalSendStatus>,
    pub alias: String,
    pub receive_dir: String,
    pub address: String,
    pub port: String,
    pub device: Option<LocalSendDevice>,
    pub send_paths: String,
    pub pin_prompt: bool,
    pub pin_value: String,
    pub pin_error: Option<String>,
    pub incoming: Option<LocalSendIncomingRequest>,
    pub incoming_dir: String,
    pub incoming_busy: bool,
    pub airdrop_ok: Option<bool>,
    pub menu_bar: bool,
    pub busy: bool,
    pub error: Option<String>,
    pub notice: Option<String>,
    pub op_id: u64,
}

impl Default for DeliveryState {
    fn default() -> Self {
        Self {
            tab: DeliveryTab::Staging,
            staging: Vec::new(),
            status: None,
            alias: String::new(),
            receive_dir: String::new(),
            address: String::new(),
            port: "53317".to_owned(),
            device: None,
            send_paths: String::new(),
            pin_prompt: false,
            pin_value: String::new(),
            pin_error: None,
            incoming: None,
            incoming_dir: String::new(),
            incoming_busy: false,
            airdrop_ok: None,
            menu_bar: false,
            busy: false,
            error: None,
            notice: None,
            op_id: 0,
        }
    }
}

/// 投送页交互动作：渲染闭包只记录，服务调用与状态变化在 `handle_delivery_action` / `pump` 里做。
#[derive(Debug, Clone)]
pub enum DeliveryAction {
    SetTab(DeliveryTab),
    Close,
    StageCurrent,
    ClearStaging,
    RemoveStaging(String),
    OpenEntry { path: String, is_dir: bool },
    Airdrop,
    ToggleMenuBar,
    Refresh,
    SetEnabled(bool),
    SaveAlias,
    SaveDir,
    ChooseDir,
    Start,
    Stop,
    Connect,
    Send,
    PinConfirm,
    PinCancel,
    IncomingAccept,
    IncomingReject,
    IncomingChooseDir,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::*;
    use contracts::RemoteServiceType;

    #[test]
    fn incoming_poll_is_due_immediately_then_every_interval() {
        let zero = std::time::Duration::ZERO;
        let one = std::time::Duration::from_millis(1000);
        assert!(due_incoming_poll(zero, None));
        assert!(due_incoming_poll(one, None));
        assert!(due_incoming_poll(one, Some(one)));
        assert!(!due_incoming_poll(
            std::time::Duration::from_millis(999),
            Some(one)
        ));
        assert!(due_incoming_poll(
            one + std::time::Duration::from_millis(1),
            Some(one)
        ));
        assert_eq!(INCOMING_POLL_INTERVAL, one);
    }

    #[test]
    fn delivery_and_sftp_form_helpers() {
        assert_eq!(
            split_send_paths(" /a , /b\n/c\r\n , "),
            vec!["/a".to_owned(), "/b".to_owned(), "/c".to_owned()]
        );
        assert_eq!(parse_localsend_port(""), Some(53317));
        assert_eq!(parse_localsend_port(" 53318 "), Some(53318));
        assert_eq!(parse_localsend_port("0"), None);
        assert_eq!(parse_localsend_port("abc"), None);
        assert_eq!(parse_sftp_port("22"), Some(22));
        assert_eq!(parse_sftp_port("0"), None);
        assert_eq!(parse_sftp_port("65536"), None);
        assert_eq!(parse_sftp_port(""), None);
        assert_eq!(service_label(RemoteServiceType::Sftp), "SFTP");
        assert_eq!(service_label(RemoteServiceType::Smb), "SMB");
        assert_eq!(service_label(RemoteServiceType::WebDav), "WebDAV");
        assert_eq!(sftp_parent_dir("/home/user/file.txt"), "/home/user");
        assert_eq!(sftp_parent_dir("/home/"), "/");
        assert_eq!(sftp_parent_dir("/"), "/");
        assert_eq!(sftp_parent_dir(""), "/");
        assert_eq!(sftp_parent_dir("file.txt"), ".");
        let form = SftpForm {
            host: " nas.local ".into(),
            port: "2222".into(),
            username: " alice ".into(),
            password: "secret".into(),
            key_path: " ".into(),
            passphrase: "pp".into(),
            trusted_fingerprint: "ignored".into(),
        };
        let request = sftp_request_from_form(&form, Some(" SHA256:abc ".into()));
        assert_eq!(request.host, "nas.local");
        assert_eq!(request.port, 2222);
        assert_eq!(request.username, "alice");
        assert_eq!(request.password.as_deref(), Some("secret"));
        assert_eq!(request.private_key_path, None);
        assert_eq!(request.key_passphrase.as_deref(), Some("pp"));
        assert_eq!(request.host_key_fingerprint.as_deref(), Some("SHA256:abc"));
        let no_fp = sftp_request_from_form(&form, None);
        assert_eq!(no_fp.host_key_fingerprint, None);
    }
}
