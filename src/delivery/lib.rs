use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream, ToSocketAddrs};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::Engine;
use contracts::{
    AppError, DeliveryService, ErrorCode, FileDeliveryEntry, LocalSendDevice,
    LocalSendIncomingFile, LocalSendIncomingRequest, LocalSendSendResult, LocalSendStatus,
    SettingsStore,
};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName, UnixTime};
use rustls::{
    ClientConfig, ClientConnection, DigitallySignedStruct, Error as TlsError, ServerConfig,
    ServerConnection, SignatureScheme, StreamOwned,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const STAGING_KEY: &str = "file_delivery_v1";
const ENABLED_KEY: &str = "localsend_enabled";
const ALIAS_KEY: &str = "localsend_alias";
const RECEIVE_DIR_KEY: &str = "localsend_receive_directory";
const FINGERPRINT_KEY: &str = "localsend_fingerprint";
const CERT_KEY: &str = "localsend_cert_pem";
const KEY_KEY: &str = "localsend_key_pem";
const DEFAULT_LOCALSEND_PORT: u16 = 53317;
const MAX_BODY: usize = 64 * 1024 * 1024;
const MAX_PREPARE_BODY: usize = 4 * 1024 * 1024;
const MAX_REGISTER_BODY: usize = 4096;
const MAX_INFO_RESPONSE: usize = 64 * 1024;
const INCOMING_TIMEOUT: Duration = Duration::from_secs(120);

#[derive(Debug, Default, Serialize, Deserialize)]
struct StagingData {
    #[serde(default)]
    entries: Vec<FileDeliveryEntry>,
    #[serde(default)]
    selected_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PeerInfo {
    alias: String,
    version: String,
    #[serde(default)]
    device_model: Option<String>,
    #[serde(default)]
    device_type: Option<String>,
    fingerprint: String,
    port: u16,
    protocol: String,
    #[serde(default)]
    download: bool,
    #[serde(default)]
    announce: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FileInfoDto {
    id: String,
    file_name: String,
    size: u64,
    file_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sha256: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PrepareRequest {
    info: PeerInfo,
    files: HashMap<String, FileInfoDto>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PrepareResponse {
    session_id: String,
    files: HashMap<String, String>,
}

#[derive(Clone)]
struct IncomingFile {
    /// 相对接收目录的路径，已校验不含父目录片段。
    name: String,
    size: u64,
    sha256: Option<String>,
    token: String,
    completed: bool,
    uploading: bool,
}

struct IncomingSession {
    peer_ip: IpAddr,
    files: HashMap<String, IncomingFile>,
    directory: PathBuf,
}

#[derive(Clone)]
struct Decision {
    accepted: bool,
    directory: Option<String>,
}

struct PendingIncoming {
    id: String,
    alias: String,
    files: Vec<IncomingFile>,
    default_directory: String,
    decision: Option<Decision>,
}

struct IncomingGate {
    state: Mutex<Option<PendingIncoming>>,
    cv: Condvar,
}

impl IncomingGate {
    fn new() -> Self {
        Self {
            state: Mutex::new(None),
            cv: Condvar::new(),
        }
    }
}

struct ServerHandle {
    port: u16,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

pub struct DeliveryManager {
    settings: Arc<dyn SettingsStore>,
    server: Mutex<Option<ServerHandle>>,
    sessions: Arc<Mutex<HashMap<String, IncomingSession>>>,
    incoming: Arc<IncomingGate>,
    last_error: Mutex<Option<String>>,
    bridge_helper: Option<PathBuf>,
    menu_bar_helper: Option<PathBuf>,
    menu_bar: Mutex<Option<std::process::Child>>,
}

fn helper_from_env(key: &str, bundled_name: &str) -> Option<PathBuf> {
    if let Some(path) = std::env::var_os(key)
        .map(PathBuf::from)
        .filter(|p| p.is_file())
    {
        return Some(path);
    }
    // 随应用包放在 Contents/MacOS 下，与主程序同目录。
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join(bundled_name)))
        .filter(|path| path.is_file())
}

impl DeliveryManager {
    pub fn new(settings: Arc<dyn SettingsStore>) -> Self {
        Self::with_helpers(
            settings,
            helper_from_env("FINDER_RUST_BRIDGE_HELPER", "ShellBridge"),
            helper_from_env("FINDER_RUST_MENUBAR_HELPER", "DeliveryMenuBar"),
        )
    }

    /// 测试用：直接指定 Swift 桥接程序路径。
    pub fn with_helpers(
        settings: Arc<dyn SettingsStore>,
        bridge_helper: Option<PathBuf>,
        menu_bar_helper: Option<PathBuf>,
    ) -> Self {
        Self {
            settings,
            server: Mutex::new(None),
            sessions: Arc::new(Mutex::new(HashMap::new())),
            incoming: Arc::new(IncomingGate::new()),
            last_error: Mutex::new(None),
            bridge_helper,
            menu_bar_helper,
            menu_bar: Mutex::new(None),
        }
    }

    fn load_staging(&self) -> Result<StagingData, AppError> {
        match self.settings.get_setting(STAGING_KEY)? {
            Some(json) => serde_json::from_str(&json)
                .map_err(|e| AppError::new(ErrorCode::Internal, format!("暂存区数据损坏: {e}"))),
            None => Ok(StagingData::default()),
        }
    }

    fn store_staging(&self, data: &StagingData) -> Result<(), AppError> {
        let json = serde_json::to_string(data)
            .map_err(|e| AppError::new(ErrorCode::Internal, e.to_string()))?;
        self.settings.set_setting(STAGING_KEY, &json)
    }

    fn alias(&self) -> String {
        self.settings
            .get_setting(ALIAS_KEY)
            .ok()
            .flatten()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| format!("Finder-Rust · {}", hostname()))
    }

    fn receive_directory(&self) -> PathBuf {
        self.settings
            .get_setting(RECEIVE_DIR_KEY)
            .ok()
            .flatten()
            .filter(|s| !s.trim().is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| home_dir().join("Downloads"))
    }

    /// 读取或生成并持久化自签名身份证书；返回 (证书 PEM, 私钥 PEM, 证书 SHA256 指纹)。
    fn ensure_identity(&self) -> Result<(String, String, String), AppError> {
        let cert = self
            .settings
            .get_setting(CERT_KEY)
            .ok()
            .flatten()
            .filter(|s| !s.trim().is_empty());
        let key = self
            .settings
            .get_setting(KEY_KEY)
            .ok()
            .flatten()
            .filter(|s| !s.trim().is_empty());
        if let (Some(cert), Some(key)) = (cert, key) {
            if let Some(fp) = cert_fingerprint(&cert) {
                let _ = self.settings.set_setting(FINGERPRINT_KEY, &fp);
                return Ok((cert, key, fp));
            }
        }
        let (cert, key) = generate_identity().map_err(|e| {
            AppError::new(
                ErrorCode::Internal,
                format!("无法生成 LocalSend 身份证书: {e}"),
            )
        })?;
        let fp = cert_fingerprint(&cert)
            .ok_or_else(|| AppError::new(ErrorCode::Internal, "无法计算证书指纹"))?;
        let _ = self.settings.set_setting(CERT_KEY, &cert);
        let _ = self.settings.set_setting(KEY_KEY, &key);
        let _ = self.settings.set_setting(FINGERPRINT_KEY, &fp);
        Ok((cert, key, fp))
    }

    fn fingerprint(&self) -> String {
        if let Ok((_, _, fp)) = self.ensure_identity() {
            return fp;
        }
        if let Ok(Some(existing)) = self.settings.get_setting(FINGERPRINT_KEY) {
            if existing.len() == 64 && existing.chars().all(|c| c.is_ascii_hexdigit()) {
                return existing.to_ascii_lowercase();
            }
        }
        let seed = format!("{}-{}", now_nanos(), std::process::id());
        let fp = hex(&Sha256::digest(seed.as_bytes()));
        let _ = self.settings.set_setting(FINGERPRINT_KEY, &fp);
        fp
    }

    fn self_info(&self, port: u16) -> PeerInfo {
        PeerInfo {
            alias: self.alias(),
            version: "2.2".into(),
            device_model: None,
            device_type: None,
            fingerprint: self.fingerprint(),
            port,
            protocol: "https".into(),
            download: false,
            announce: false,
        }
    }

    fn status(&self) -> LocalSendStatus {
        let running = self
            .server
            .lock()
            .map(|g| g.as_ref().map(|s| (s.port, s.thread.is_some())))
            .ok()
            .flatten();
        LocalSendStatus {
            enabled: self
                .settings
                .get_setting(ENABLED_KEY)
                .ok()
                .flatten()
                .map(|v| v != "false")
                .unwrap_or(true),
            running: running.is_some(),
            listening_port: running.map(|(p, _)| p).unwrap_or(0),
            alias: self.alias(),
            receive_directory: self.receive_directory().to_string_lossy().into_owned(),
            fingerprint: self.fingerprint(),
            last_error: self.last_error.lock().ok().and_then(|g| g.clone()),
        }
    }
}

impl DeliveryService for DeliveryManager {
    fn list_staging(&self) -> Result<Vec<FileDeliveryEntry>, AppError> {
        Ok(self.load_staging()?.entries)
    }

    fn add_staging(&self, paths: Vec<String>) -> Result<Vec<FileDeliveryEntry>, AppError> {
        let mut data = self.load_staging()?;
        for raw in paths {
            let path = PathBuf::from(raw.trim());
            if raw.trim().is_empty() {
                continue;
            }
            let location = path.to_string_lossy().into_owned();
            if data.entries.iter().any(|e| e.location == location) {
                continue;
            }
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| location.clone());
            let id = hex(&Sha256::digest(
                format!("{location}-{}", now_nanos()).as_bytes(),
            ))[..16]
                .to_string();
            data.entries.push(FileDeliveryEntry {
                id,
                name,
                location,
                current_location: None,
            });
        }
        self.store_staging(&data)?;
        Ok(data.entries)
    }

    fn remove_staging(&self, id: &str) -> Result<Vec<FileDeliveryEntry>, AppError> {
        let mut data = self.load_staging()?;
        data.entries.retain(|e| e.id != id);
        self.store_staging(&data)?;
        Ok(data.entries)
    }

    fn clear_staging(&self) -> Result<(), AppError> {
        self.store_staging(&StagingData::default())
    }

    fn update_staging(
        &self,
        id: &str,
        current_location: Option<String>,
    ) -> Result<Vec<FileDeliveryEntry>, AppError> {
        let mut data = self.load_staging()?;
        let entry = data
            .entries
            .iter_mut()
            .find(|e| e.id == id)
            .ok_or_else(|| AppError::new(ErrorCode::NotFound, "暂存条目不存在"))?;
        entry.current_location = current_location;
        self.store_staging(&data)?;
        Ok(data.entries)
    }

    fn localsend_status(&self) -> LocalSendStatus {
        self.status()
    }

    fn localsend_set_enabled(&self, enabled: bool) -> Result<LocalSendStatus, AppError> {
        self.settings
            .set_setting(ENABLED_KEY, if enabled { "true" } else { "false" })?;
        if !enabled {
            let _ = self.localsend_stop();
        }
        Ok(self.status())
    }

    fn localsend_set_alias(&self, alias: &str) -> Result<LocalSendStatus, AppError> {
        let trimmed = alias.trim();
        let value = if trimmed.is_empty() {
            format!("Finder-Rust · {}", hostname())
        } else {
            trimmed.to_string()
        };
        self.settings.set_setting(ALIAS_KEY, &value)?;
        Ok(self.status())
    }

    fn localsend_set_receive_directory(&self, path: &str) -> Result<LocalSendStatus, AppError> {
        let dir = PathBuf::from(path.trim());
        if path.trim().is_empty() || !dir.is_absolute() {
            return Err(AppError::new(
                ErrorCode::InvalidPath,
                "接收目录必须是绝对路径",
            ));
        }
        std::fs::create_dir_all(&dir)
            .map_err(|e| AppError::new(ErrorCode::Io, format!("无法创建接收目录: {e}")))?;
        self.settings
            .set_setting(RECEIVE_DIR_KEY, &dir.to_string_lossy())?;
        Ok(self.status())
    }

    fn localsend_start(&self) -> Result<LocalSendStatus, AppError> {
        if !self.status().enabled {
            return Err(AppError::new(
                ErrorCode::PermissionDenied,
                "LocalSend 已关闭",
            ));
        }
        {
            let guard = self.server.lock().unwrap_or_else(|e| e.into_inner());
            if guard.is_some() {
                return Ok(self.status());
            }
        }
        let (cert, key, fingerprint) = self.ensure_identity()?;
        let config = Arc::new(
            server_config(&cert, &key)
                .map_err(|e| AppError::new(ErrorCode::Internal, format!("无法初始化 TLS: {e}")))?,
        );
        let listener = TcpListener::bind(("0.0.0.0", DEFAULT_LOCALSEND_PORT))
            .or_else(|_| TcpListener::bind(("0.0.0.0", 0)))
            .map_err(|e| AppError::new(ErrorCode::Io, format!("无法监听端口: {e}")))?;
        let port = listener
            .local_addr()
            .map(|a| a.port())
            .map_err(|_| AppError::new(ErrorCode::Io, "无法获取监听端口"))?;
        listener
            .set_nonblocking(true)
            .map_err(|e| AppError::new(ErrorCode::Io, format!("无法设置监听模式: {e}")))?;
        let stop = Arc::new(AtomicBool::new(false));
        let stop_flag = Arc::clone(&stop);
        let sessions = Arc::clone(&self.sessions);
        let incoming = Arc::clone(&self.incoming);
        let handler = Handler {
            alias: self.alias(),
            fingerprint,
            port,
            receive_dir: self.receive_directory(),
            sessions,
            incoming,
        };
        let thread = thread::spawn(move || {
            while !stop_flag.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let handler = handler.clone();
                        let config = Arc::clone(&config);
                        thread::spawn(move || {
                            let _ = serve_connection(stream, config, handler);
                        });
                    }
                    Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(30));
                    }
                    Err(_) => break,
                }
            }
        });
        *self.server.lock().unwrap_or_else(|e| e.into_inner()) = Some(ServerHandle {
            port,
            stop,
            thread: Some(thread),
        });
        if let Ok(mut err) = self.last_error.lock() {
            *err = None;
        }
        Ok(self.status())
    }

    fn localsend_stop(&self) -> Result<LocalSendStatus, AppError> {
        // 唤醒等待确认的接收请求，避免服务线程退出后连接悬挂。
        if let Ok(mut guard) = self.incoming.state.lock() {
            if let Some(pending) = guard.as_mut() {
                pending.decision = Some(Decision {
                    accepted: false,
                    directory: None,
                });
            }
            self.incoming.cv.notify_all();
        }
        let handle = self.server.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(mut handle) = handle {
            handle.stop.store(true, Ordering::Relaxed);
            if let Some(thread) = handle.thread.take() {
                let _ = thread.join();
            }
        }
        Ok(self.status())
    }

    fn localsend_connect(&self, address: &str, port: u16) -> Result<LocalSendDevice, AppError> {
        let ip = validate_ip(address)?;
        if port == 0 {
            return Err(AppError::new(ErrorCode::InvalidPath, "端口须为 1–65535"));
        }
        let url = format!("https://{}:{port}/api/localsend/v2/info", format_host(ip));
        let response = http_request(
            &url,
            "GET",
            &[],
            None,
            Duration::from_secs(5),
            None,
            MAX_INFO_RESPONSE,
        )
        .map_err(|e| AppError::new(ErrorCode::Io, format!("无法连接对方设备: {e}")))?;
        if response.status < 200 || response.status >= 300 {
            return Err(AppError::new(
                ErrorCode::Io,
                format!("对方返回错误状态: {}", response.status),
            ));
        }
        let info: PeerInfo = serde_json::from_slice(&response.body)
            .map_err(|e| AppError::new(ErrorCode::Io, format!("对方响应格式不正确: {e}")))?;
        validate_peer(&info)?;
        let cert_fp = response.cert_fingerprint.unwrap_or_default();
        if cert_fp.is_empty() || !cert_fp.eq_ignore_ascii_case(&info.fingerprint) {
            return Err(AppError::new(
                ErrorCode::PermissionDenied,
                "对方证书指纹与设备指纹不一致",
            ));
        }
        if info.fingerprint.eq_ignore_ascii_case(&self.fingerprint()) {
            return Err(AppError::new(ErrorCode::InvalidPath, "不能连接本机自己"));
        }
        Ok(LocalSendDevice {
            alias: info.alias,
            fingerprint: info.fingerprint.to_ascii_lowercase(),
            address: ip.to_string(),
            port,
            protocol: "https".into(),
        })
    }

    fn localsend_send(
        &self,
        device: &LocalSendDevice,
        paths: Vec<String>,
        pin: Option<String>,
    ) -> Result<LocalSendSendResult, AppError> {
        if device.protocol != "http" && device.protocol != "https" {
            return Err(AppError::new(ErrorCode::Unsupported, "不支持的传输协议"));
        }
        if device.port == 0 {
            return Err(AppError::new(ErrorCode::InvalidPath, "端口须为 1–65535"));
        }
        let (files, mut skipped) = collect_files(&paths)?;
        if files.is_empty() {
            return Err(AppError::new(ErrorCode::NotFound, "没有可发送的文件"));
        }
        let scheme = if device.protocol == "https" {
            "https"
        } else {
            "http"
        };
        let host = if device.address.contains(':') && !device.address.starts_with('[') {
            format!("[{}]", device.address)
        } else {
            device.address.clone()
        };
        let base = format!("{scheme}://{host}:{}/api/localsend/v2", device.port);
        let expected = if device.protocol == "https" {
            Some(device.fingerprint.clone())
        } else {
            None
        };
        let mut file_map = HashMap::new();
        for (index, file) in files.iter().enumerate() {
            file_map.insert(
                index.to_string(),
                FileInfoDto {
                    id: index.to_string(),
                    file_name: file.name.clone(),
                    size: file.size,
                    file_type: "application/octet-stream".into(),
                    sha256: None,
                },
            );
        }
        let prepare = PrepareRequest {
            info: self.self_info(0),
            files: file_map,
        };
        let prepare_body = serde_json::to_vec(&prepare)
            .map_err(|e| AppError::new(ErrorCode::Internal, e.to_string()))?;
        let mut response = http_request(
            &format!("{base}/prepare-upload"),
            "POST",
            &[("Content-Type", "application/json")],
            Some(&prepare_body),
            Duration::from_secs(15 * 60),
            expected.as_deref(),
            MAX_BODY,
        );
        let had_pin = pin.as_deref().is_some_and(|p| !p.trim().is_empty());
        let mut pin_used = pin.filter(|p| !p.trim().is_empty());
        if matches!(&response, Ok(r) if r.status == 401) {
            let Some(code) = pin_used.take() else {
                return Err(AppError::new(
                    ErrorCode::PermissionDenied,
                    "对方需要 PIN 码确认",
                ));
            };
            response = http_request(
                &format!("{base}/prepare-upload?pin={}", percent_encode(&code)),
                "POST",
                &[("Content-Type", "application/json")],
                Some(&prepare_body),
                Duration::from_secs(15 * 60),
                expected.as_deref(),
                MAX_BODY,
            );
        }
        let response =
            response.map_err(|e| AppError::new(ErrorCode::Io, format!("对方拒绝接收: {e}")))?;
        match response.status {
            200 | 201 => {}
            204 => return Err(AppError::new(ErrorCode::Io, "对方没有返回可用会话")),
            401 => {
                return Err(AppError::new(
                    ErrorCode::PermissionDenied,
                    if had_pin {
                        "PIN 错误。"
                    } else {
                        "对方需要 PIN 码确认"
                    },
                ))
            }
            403 => return Err(AppError::new(ErrorCode::PermissionDenied, "对方拒绝接收。")),
            409 => return Err(AppError::new(ErrorCode::Io, "对方正在处理其他传输。")),
            status => {
                return Err(AppError::new(
                    ErrorCode::Io,
                    format!("对方拒绝接收（状态 {status}）"),
                ))
            }
        }
        let accepted: PrepareResponse = serde_json::from_slice(&response.body)
            .map_err(|e| AppError::new(ErrorCode::Io, format!("对方响应格式不正确: {e}")))?;
        if accepted.session_id.is_empty() {
            return Err(AppError::new(ErrorCode::Io, "对方返回了无效会话"));
        }
        for id in accepted.files.keys() {
            if !files
                .iter()
                .enumerate()
                .any(|(index, _)| index.to_string() == *id)
            {
                return Err(AppError::new(ErrorCode::Io, "对方返回了未知文件编号"));
            }
        }
        let mut sent = 0u32;
        let cancel_url = format!(
            "{base}/cancel?sessionId={}",
            percent_encode(&accepted.session_id)
        );
        for (index, file) in files.iter().enumerate() {
            let id = index.to_string();
            let Some(token) = accepted.files.get(&id) else {
                skipped.push(file.path.to_string_lossy().into_owned());
                continue;
            };
            let url = format!(
                "{base}/upload?sessionId={}&fileId={id}&token={}",
                percent_encode(&accepted.session_id),
                percent_encode(token)
            );
            let bytes = std::fs::read(&file.path).map_err(|e| {
                let _ = http_request(
                    &cancel_url,
                    "POST",
                    &[],
                    None,
                    Duration::from_secs(10),
                    expected.as_deref(),
                    MAX_INFO_RESPONSE,
                );
                AppError::new(
                    ErrorCode::Io,
                    format!("无法读取 {}: {e}", file.path.display()),
                )
            })?;
            let uploaded = http_request(
                &url,
                "POST",
                &[("Content-Type", "application/octet-stream")],
                Some(&bytes),
                Duration::from_secs(15 * 60),
                expected.as_deref(),
                MAX_INFO_RESPONSE,
            );
            match uploaded {
                Ok(r) if (200..300).contains(&r.status) => sent += 1,
                Ok(r) => {
                    let _ = http_request(
                        &cancel_url,
                        "POST",
                        &[],
                        None,
                        Duration::from_secs(10),
                        expected.as_deref(),
                        MAX_INFO_RESPONSE,
                    );
                    return Err(AppError::new(
                        ErrorCode::Io,
                        format!("发送 {} 失败（状态 {}）", file.name, r.status),
                    ));
                }
                Err(e) => {
                    let _ = http_request(
                        &cancel_url,
                        "POST",
                        &[],
                        None,
                        Duration::from_secs(10),
                        expected.as_deref(),
                        MAX_INFO_RESPONSE,
                    );
                    return Err(AppError::new(
                        ErrorCode::Io,
                        format!("发送 {} 失败: {e}", file.name),
                    ));
                }
            }
        }
        Ok(LocalSendSendResult { sent, skipped })
    }

    fn localsend_pending_incoming(&self) -> Option<LocalSendIncomingRequest> {
        let guard = self.incoming.state.lock().ok()?;
        let pending = guard.as_ref()?;
        if pending.decision.is_some() {
            return None;
        }
        Some(LocalSendIncomingRequest {
            id: pending.id.clone(),
            alias: pending.alias.clone(),
            files: pending
                .files
                .iter()
                .map(|f| LocalSendIncomingFile {
                    id: f.name.clone(),
                    file_name: f.name.clone(),
                    size: f.size,
                })
                .collect(),
            default_directory: pending.default_directory.clone(),
        })
    }

    fn localsend_respond_incoming(
        &self,
        id: &str,
        accepted: bool,
        directory: Option<String>,
    ) -> Result<(), AppError> {
        let mut guard = self
            .incoming
            .state
            .lock()
            .map_err(|_| AppError::new(ErrorCode::Internal, "接收状态锁定失败"))?;
        let Some(pending) = guard.as_mut() else {
            return Err(AppError::new(ErrorCode::NotFound, "没有待确认的接收请求"));
        };
        if pending.id != id {
            return Err(AppError::new(ErrorCode::NotFound, "接收请求已过期"));
        }
        pending.decision = Some(Decision {
            accepted,
            directory,
        });
        self.incoming.cv.notify_all();
        Ok(())
    }

    fn airdrop_supported(&self) -> bool {
        self.bridge_helper.is_some()
    }

    fn airdrop_send(&self, paths: Vec<String>) -> Result<(), AppError> {
        let helper = self
            .bridge_helper
            .as_ref()
            .ok_or_else(|| AppError::new(ErrorCode::Unsupported, "AirDrop 需要 macOS 桥接程序"))?;
        if paths.is_empty() {
            return Err(AppError::new(ErrorCode::InvalidPath, "没有可发送的文件"));
        }
        let output = std::process::Command::new(helper)
            .arg("airdrop")
            .args(&paths)
            .output()
            .map_err(|e| AppError::new(ErrorCode::Io, format!("无法启动 AirDrop 桥接: {e}")))?;
        let stdout = String::from_utf8_lossy(&output.stdout);
        let result = stdout
            .lines()
            .rev()
            .find_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
            .and_then(|v| v.get("result").and_then(|r| r.as_str()).map(str::to_string));
        match result.as_deref() {
            Some("sent") => Ok(()),
            Some("cancelled") => Err(AppError::new(ErrorCode::Cancelled, "已取消 AirDrop")),
            Some("failed") => Err(AppError::new(
                ErrorCode::Internal,
                stdout.trim().to_string(),
            )),
            _ => Err(AppError::new(
                ErrorCode::Internal,
                if output.status.success() {
                    "AirDrop 桥接没有返回结果".to_string()
                } else {
                    let stderr = String::from_utf8_lossy(&output.stderr);
                    if stderr.trim().is_empty() {
                        "AirDrop 发送失败".to_string()
                    } else {
                        stderr.trim().to_string()
                    }
                },
            )),
        }
    }

    fn menu_bar_running(&self) -> bool {
        let mut guard = self.menu_bar.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(child) = guard.as_mut() {
            if matches!(child.try_wait(), Ok(Some(_))) {
                *guard = None;
            }
        }
        guard.is_some()
    }

    fn menu_bar_start(&self, open_command: String) -> Result<(), AppError> {
        if self.menu_bar_running() {
            return Ok(());
        }
        let helper = self.menu_bar_helper.as_ref().ok_or_else(|| {
            AppError::new(ErrorCode::Unsupported, "菜单栏入口需要 macOS 桥接程序")
        })?;
        let child = std::process::Command::new(helper)
            .arg("--open-cmd")
            .arg(open_command)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .map_err(|e| AppError::new(ErrorCode::Io, format!("无法启动菜单栏入口: {e}")))?;
        *self.menu_bar.lock().unwrap_or_else(|e| e.into_inner()) = Some(child);
        Ok(())
    }

    fn menu_bar_stop(&self) -> Result<(), AppError> {
        if let Some(mut child) = self
            .menu_bar
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            let _ = child.kill();
            let _ = child.wait();
        }
        Ok(())
    }
}

struct SendFile {
    path: PathBuf,
    /// 相对路径，目录内文件保留子目录结构。
    name: String,
    size: u64,
}

fn collect_files(paths: &[String]) -> Result<(Vec<SendFile>, Vec<String>), AppError> {
    let mut files = Vec::new();
    let mut skipped = Vec::new();
    let mut seen = HashSet::new();
    for raw in paths {
        let path = PathBuf::from(raw.trim());
        if raw.trim().is_empty() {
            continue;
        }
        let key = std::fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
        if !seen.insert(key) {
            continue;
        }
        let meta = match std::fs::symlink_metadata(&path) {
            Ok(m) => m,
            Err(_) => {
                skipped.push(raw.clone());
                continue;
            }
        };
        if meta.file_type().is_symlink() {
            skipped.push(raw.clone());
            continue;
        }
        if meta.is_file() {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            if validate_relative_name(&name).is_ok() {
                files.push(SendFile {
                    path,
                    name,
                    size: meta.len(),
                });
            } else {
                skipped.push(raw.clone());
            }
        } else if meta.is_dir() {
            let root = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            if root.is_empty() || validate_relative_name(&root).is_err() {
                skipped.push(raw.clone());
                continue;
            }
            collect_dir(&path, &root, &mut files);
        } else {
            skipped.push(raw.clone());
        }
    }
    Ok((files, skipped))
}

fn collect_dir(dir: &Path, prefix: &str, files: &mut Vec<SendFile>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut children: Vec<_> = entries.flatten().collect();
    children.sort_by_key(|entry| entry.file_name());
    for entry in children {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.is_empty()
            || name == "."
            || name == ".."
            || name.contains('/')
            || name.contains('\\')
        {
            continue;
        }
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        let relative = format!("{prefix}/{name}");
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            collect_dir(&path, &relative, files);
        } else if meta.is_file() {
            files.push(SendFile {
                path,
                name: relative,
                size: meta.len(),
            });
        }
    }
}

fn validate_peer(info: &PeerInfo) -> Result<(), AppError> {
    if info.alias.trim().is_empty()
        || info.alias.chars().count() > 256
        || info.fingerprint.len() != 64
        || !info.fingerprint.chars().all(|c| c.is_ascii_hexdigit())
        || !info.version.starts_with("2.")
        || (info.protocol != "http" && info.protocol != "https")
    {
        return Err(AppError::new(ErrorCode::Io, "对方设备信息无效"));
    }
    Ok(())
}

fn validate_register_peer(info: &PeerInfo) -> Result<(), AppError> {
    if info.port == 0
        || (info.protocol != "http" && info.protocol != "https")
        || !info.version.starts_with("2.")
        || info.fingerprint.trim().is_empty()
        || info.fingerprint.len() > 128
        || info.alias.trim().is_empty()
        || info.alias.chars().count() > 256
    {
        return Err(AppError::new(ErrorCode::Io, "对方设备信息无效"));
    }
    Ok(())
}

/// 校验并规范化接收文件的相对路径，拒绝绝对路径与父目录片段。
fn validate_relative_name(name: &str) -> Result<String, AppError> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.starts_with('/') || trimmed.contains('\0') {
        return Err(AppError::new(ErrorCode::InvalidPath, "文件名无效"));
    }
    let normalized = trimmed.replace('\\', "/");
    let mut parts = Vec::new();
    for segment in normalized.split('/') {
        if segment.is_empty() || segment == "." || segment == ".." {
            return Err(AppError::new(ErrorCode::InvalidPath, "文件名无效"));
        }
        if segment.chars().any(|c| c.is_control()) {
            return Err(AppError::new(ErrorCode::InvalidPath, "文件名无效"));
        }
        parts.push(segment);
    }
    if parts.is_empty() {
        return Err(AppError::new(ErrorCode::InvalidPath, "文件名无效"));
    }
    Ok(parts.join("/"))
}

fn safe_join(base: &Path, relative: &str) -> Result<PathBuf, AppError> {
    let normalized = validate_relative_name(relative)?;
    let mut target = base.to_path_buf();
    for component in Path::new(&normalized).components() {
        match component {
            Component::Normal(part) => target.push(part),
            _ => return Err(AppError::new(ErrorCode::InvalidPath, "文件名无效")),
        }
    }
    Ok(target)
}

#[derive(Clone)]
struct Handler {
    alias: String,
    fingerprint: String,
    port: u16,
    receive_dir: PathBuf,
    sessions: Arc<Mutex<HashMap<String, IncomingSession>>>,
    incoming: Arc<IncomingGate>,
}

struct HttpRequest {
    method: String,
    path: String,
    query: String,
    body: Vec<u8>,
    peer_ip: IpAddr,
}

impl Handler {
    fn info(&self) -> PeerInfo {
        PeerInfo {
            alias: self.alias.clone(),
            version: "2.2".into(),
            device_model: None,
            device_type: None,
            fingerprint: self.fingerprint.clone(),
            port: self.port,
            protocol: "https".into(),
            download: false,
            announce: false,
        }
    }

    fn dispatch(&self, req: HttpRequest) -> (u16, String) {
        let method = req.method.as_str();
        let path = req.path.as_str();
        let query = req.query.as_str();
        let json = |code: u16, value: &PeerInfo| -> (u16, String) {
            (
                code,
                serde_json::to_string(value).unwrap_or_else(|_| "{}".into()),
            )
        };
        match (method, path) {
            ("GET", "/api/localsend/v1/info") | ("GET", "/api/localsend/v2/info") => {
                let params = parse_query(query);
                if params
                    .get("fingerprint")
                    .is_some_and(|fp| fp.eq_ignore_ascii_case(&self.fingerprint))
                {
                    return (412, "{}".into());
                }
                json(200, &self.info())
            }
            ("POST", "/api/localsend/v2/register") => {
                if req.body.len() > MAX_REGISTER_BODY {
                    return (400, "{}".into());
                }
                let Ok(info) = serde_json::from_slice::<PeerInfo>(&req.body) else {
                    return (400, "{}".into());
                };
                if validate_register_peer(&info).is_err() {
                    return (400, "{}".into());
                }
                json(200, &self.info())
            }
            ("POST", "/api/localsend/v2/prepare-upload") => self.prepare_upload(&req),
            ("POST", "/api/localsend/v2/upload") => self.upload(&req),
            ("POST", "/api/localsend/v2/cancel") => {
                let params = parse_query(query);
                if let Some(id) = params.get("sessionId") {
                    self.sessions
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .remove(id);
                }
                (200, "{}".into())
            }
            _ => (404, "{}".into()),
        }
    }

    fn prepare_upload(&self, req: &HttpRequest) -> (u16, String) {
        if req.body.len() > MAX_PREPARE_BODY {
            return (413, "{}".into());
        }
        let Ok(prepare) = serde_json::from_slice::<PrepareRequest>(&req.body) else {
            return (400, "{}".into());
        };
        if validate_peer(&prepare.info).is_err()
            || prepare.files.is_empty()
            || prepare.files.len() > 10_000
        {
            return (400, "{}".into());
        }
        let mut files = HashMap::new();
        let mut incoming_files = Vec::new();
        for (id, file) in prepare.files {
            if file.id != id {
                return (400, "{}".into());
            }
            let Ok(name) = validate_relative_name(&file.file_name) else {
                return (400, "{}".into());
            };
            if let Some(hash) = &file.sha256 {
                if hash.len() != 64 || !hash.chars().all(|c| c.is_ascii_hexdigit()) {
                    return (400, "{}".into());
                }
            }
            if file.size > MAX_BODY as u64 {
                return (413, "{}".into());
            }
            let entry = IncomingFile {
                name,
                size: file.size,
                sha256: file.sha256.map(|s| s.to_ascii_lowercase()),
                token: String::new(),
                completed: false,
                uploading: false,
            };
            incoming_files.push(entry.clone());
            files.insert(id, entry);
        }
        if !self
            .sessions
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_empty()
        {
            return (409, "{}".into());
        }
        let pending_id = random_hex(16);
        {
            let mut guard = self
                .incoming
                .state
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if guard.is_some() {
                return (409, "{}".into());
            }
            *guard = Some(PendingIncoming {
                id: pending_id.clone(),
                alias: prepare.info.alias.clone(),
                files: incoming_files,
                default_directory: self.receive_dir.to_string_lossy().into_owned(),
                decision: None,
            });
        }
        let deadline = Instant::now() + INCOMING_TIMEOUT;
        let decision = {
            let mut guard = self
                .incoming
                .state
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            loop {
                if let Some(pending) = guard.as_ref() {
                    if let Some(decision) = &pending.decision {
                        break Some(decision.clone());
                    }
                }
                let remaining = deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    break None;
                }
                let (next, _) = self.incoming.cv.wait_timeout(guard, remaining).unwrap();
                guard = next;
            }
        };
        {
            let mut guard = self
                .incoming
                .state
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if guard
                .as_ref()
                .is_some_and(|pending| pending.id == pending_id)
            {
                *guard = None;
            }
        }
        let Some(decision) = decision else {
            return (403, "{}".into());
        };
        if !decision.accepted {
            return (403, "{}".into());
        }
        let directory = decision
            .directory
            .filter(|d| !d.trim().is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| self.receive_dir.clone());
        if !directory.is_absolute() || std::fs::create_dir_all(&directory).is_err() {
            return (500, "{}".into());
        }
        let session_id = random_hex(16);
        let mut tokens = HashMap::new();
        let mut session_files = HashMap::new();
        for (id, file) in files {
            let token = random_hex(24);
            tokens.insert(id.clone(), token.clone());
            session_files.insert(id, IncomingFile { token, ..file });
        }
        self.sessions
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(
                session_id.clone(),
                IncomingSession {
                    peer_ip: req.peer_ip,
                    files: session_files,
                    directory: directory.clone(),
                },
            );
        (
            200,
            serde_json::to_string(&PrepareResponse {
                session_id,
                files: tokens,
            })
            .unwrap_or_else(|_| "{}".into()),
        )
    }

    fn upload(&self, req: &HttpRequest) -> (u16, String) {
        let params = parse_query(&req.query);
        let session_id = params.get("sessionId").cloned().unwrap_or_default();
        let file_id = params.get("fileId").cloned().unwrap_or_default();
        let token = params.get("token").cloned().unwrap_or_default();
        let directory = {
            let mut sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            let Some(session) = sessions.get_mut(&session_id) else {
                return (409, "{}".into());
            };
            if session.peer_ip != req.peer_ip {
                return (403, "{}".into());
            }
            let Some(file) = session.files.get_mut(&file_id) else {
                return (403, "{}".into());
            };
            if file.token != token || file.completed || file.uploading {
                return (403, "{}".into());
            }
            if req.body.len() as u64 != file.size {
                return (422, "{}".into());
            }
            if let Some(expected) = &file.sha256 {
                let actual = hex(&Sha256::digest(&req.body));
                if !actual.eq_ignore_ascii_case(expected) {
                    return (422, "{}".into());
                }
            }
            file.uploading = true;
            session.directory.clone()
        };
        let result = self.write_upload(&session_id, &file_id, &directory, &req.body);
        if let Ok(sessions) = self.sessions.lock().as_mut() {
            if let Some(file) = sessions
                .get_mut(&session_id)
                .and_then(|session| session.files.get_mut(&file_id))
            {
                file.uploading = false;
                if result.0 == 200 {
                    file.completed = true;
                }
            }
        }
        result
    }

    fn write_upload(
        &self,
        session_id: &str,
        file_id: &str,
        directory: &Path,
        body: &[u8],
    ) -> (u16, String) {
        let name = {
            let sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            let Some(file) = sessions.get(session_id).and_then(|s| s.files.get(file_id)) else {
                return (409, "{}".into());
            };
            file.name.clone()
        };
        let target = match safe_join(directory, &name) {
            Ok(path) => unique_upload_target(path),
            Err(_) => return (400, "{}".into()),
        };
        if let Some(parent) = target.parent() {
            if std::fs::create_dir_all(parent).is_err() {
                return (500, "{}".into());
            }
        }
        let part = target.with_file_name(format!(
            "{}.part",
            target
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "upload".into())
        ));
        if std::fs::write(&part, body).is_err() {
            let _ = std::fs::remove_file(&part);
            return (500, "{}".into());
        }
        if std::fs::rename(&part, &target).is_err() {
            let _ = std::fs::remove_file(&part);
            return (500, "{}".into());
        }
        (200, "{}".into())
    }
}

fn unique_upload_target(target: PathBuf) -> PathBuf {
    if target.symlink_metadata().is_err() {
        return target;
    }
    let parent = target.parent().unwrap_or_else(|| Path::new("."));
    let stem = target
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "upload".into());
    let ext = target
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    for i in 1u32..10_000 {
        let candidate = parent.join(format!("{stem} ({i}){ext}"));
        if candidate.symlink_metadata().is_err() {
            return candidate;
        }
    }
    target
}

// ---------- TLS / HTTP 基础设施 ----------

fn install_provider() {
    let _ = rustls::crypto::ring::default_provider().install_default();
}

fn decode_pem(pem: &str, label: &str) -> Option<Vec<u8>> {
    let begin = format!("BEGIN {label}");
    let end = format!("END {label}");
    let mut inside = false;
    let mut data = String::new();
    for line in pem.lines() {
        let line = line.trim();
        if line.contains(&begin) {
            inside = true;
            continue;
        }
        if line.contains(&end) {
            break;
        }
        if inside {
            data.push_str(line);
        }
    }
    base64::engine::general_purpose::STANDARD.decode(data).ok()
}

fn cert_fingerprint(cert_pem: &str) -> Option<String> {
    let der = decode_pem(cert_pem, "CERTIFICATE")?;
    Some(hex(&Sha256::digest(&der)))
}

fn generate_identity() -> Result<(String, String), String> {
    let dir = std::env::temp_dir().join(format!("finder-rust-localsend-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let cert_path = dir.join("cert.pem");
    let key_path = dir.join("key.pem");
    let output = std::process::Command::new("/usr/bin/openssl")
        .args([
            "req",
            "-x509",
            "-newkey",
            "rsa:2048",
            "-nodes",
            "-keyout",
            key_path.to_string_lossy().as_ref(),
            "-out",
            cert_path.to_string_lossy().as_ref(),
            "-subj",
            "/CN=Finder-Rust LocalSend",
            "-days",
            "3650",
            "-addext",
            "basicConstraints=critical,CA:FALSE",
            "-addext",
            "keyUsage=critical,digitalSignature,keyEncipherment",
        ])
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| format!("无法执行 openssl: {e}"))?;
    if !output.status.success() {
        let _ = std::fs::remove_dir_all(&dir);
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
    }
    let cert = std::fs::read_to_string(&cert_path).map_err(|e| e.to_string())?;
    let key = std::fs::read_to_string(&key_path).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_dir_all(&dir);
    Ok((cert, key))
}

fn server_config(cert_pem: &str, key_pem: &str) -> Result<ServerConfig, String> {
    install_provider();
    let cert_der = decode_pem(cert_pem, "CERTIFICATE").ok_or("证书格式无效")?;
    let key_der = decode_pem(key_pem, "PRIVATE KEY").ok_or("私钥格式无效")?;
    let certs = vec![CertificateDer::from(cert_der)];
    let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key_der));
    ServerConfig::builder()
        .with_no_client_auth()
        .with_single_cert(certs, key)
        .map_err(|e| e.to_string())
}

#[derive(Debug)]
struct CaptureVerifier {
    expected: Option<String>,
    captured: Arc<Mutex<Option<String>>>,
}

impl ServerCertVerifier for CaptureVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, TlsError> {
        let fp = hex(&Sha256::digest(end_entity.as_ref()));
        if let Some(expected) = &self.expected {
            if !expected.eq_ignore_ascii_case(&fp) {
                return Err(TlsError::General("certificate fingerprint mismatch".into()));
            }
        }
        *self.captured.lock().unwrap_or_else(|e| e.into_inner()) = Some(fp);
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, TlsError> {
        rustls::crypto::verify_tls12_signature(
            message,
            cert,
            dss,
            &rustls::crypto::ring::default_provider().signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, TlsError> {
        rustls::crypto::verify_tls13_signature(
            message,
            cert,
            dss,
            &rustls::crypto::ring::default_provider().signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        rustls::crypto::ring::default_provider()
            .signature_verification_algorithms
            .supported_schemes()
    }
}

fn client_config(expected: Option<String>, captured: Arc<Mutex<Option<String>>>) -> ClientConfig {
    install_provider();
    ClientConfig::builder()
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(CaptureVerifier { expected, captured }))
        .with_no_client_auth()
}

struct ClientResponse {
    status: u16,
    body: Vec<u8>,
    cert_fingerprint: Option<String>,
}

fn split_url(url: &str) -> Result<(String, String, u16, String), String> {
    let (scheme, rest) = url.split_once("://").ok_or("URL 格式无效")?;
    let scheme = scheme.to_ascii_lowercase();
    if scheme != "http" && scheme != "https" {
        return Err("不支持的协议".into());
    }
    let (authority, path) = match rest.split_once('/') {
        Some((a, p)) => (a, format!("/{p}")),
        None => (rest, "/".into()),
    };
    let (host, port) = if authority.starts_with('[') {
        let end = authority.find(']').ok_or("IPv6 地址格式无效")?;
        let host = authority[1..end].to_string();
        let tail = &authority[end + 1..];
        let port = match tail.strip_prefix(':') {
            Some(p) => p.parse::<u16>().map_err(|_| "端口无效")?,
            None if tail.is_empty() => {
                if scheme == "https" {
                    443
                } else {
                    80
                }
            }
            None => return Err("地址格式无效".into()),
        };
        (host, port)
    } else if let Some((h, p)) = authority.rsplit_once(':') {
        (h.to_string(), p.parse::<u16>().map_err(|_| "端口无效")?)
    } else {
        (
            authority.to_string(),
            if scheme == "https" { 443 } else { 80 },
        )
    };
    if host.is_empty() || port == 0 {
        return Err("地址或端口无效".into());
    }
    Ok((scheme, host, port, path))
}

trait ReadWrite: Read + Write {}
impl<T: Read + Write> ReadWrite for T {}

fn http_request(
    url: &str,
    method: &str,
    headers: &[(&str, &str)],
    body: Option<&[u8]>,
    timeout: Duration,
    expected_fp: Option<&str>,
    max_response: usize,
) -> Result<ClientResponse, String> {
    let (scheme, host, port, path) = split_url(url)?;
    let host_header = if host.contains(':') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    };
    let addrs: Vec<SocketAddr> = (host.as_str(), port)
        .to_socket_addrs()
        .map_err(|e| format!("无法解析主机: {e}"))?
        .collect();
    let addr = addrs.first().copied().ok_or("找不到目标地址")?;
    let connect_timeout = timeout.min(Duration::from_secs(5));
    let tcp =
        TcpStream::connect_timeout(&addr, connect_timeout).map_err(|e| format!("连接失败: {e}"))?;
    tcp.set_read_timeout(Some(timeout)).ok();
    tcp.set_write_timeout(Some(timeout)).ok();
    let captured = Arc::new(Mutex::new(None));
    let mut transport: Box<dyn ReadWrite> = if scheme == "https" {
        let config = client_config(expected_fp.map(str::to_string), Arc::clone(&captured));
        let server_name = ServerName::try_from(host.clone()).map_err(|_| "主机名无效")?;
        let conn = ClientConnection::new(Arc::new(config), server_name)
            .map_err(|e| format!("TLS 初始化失败: {e}"))?;
        Box::new(StreamOwned::new(conn, tcp))
    } else {
        Box::new(tcp)
    };
    let payload = body.unwrap_or(&[]);
    let mut request = format!(
        "{method} {path} HTTP/1.1\r\nHost: {host_header}\r\nConnection: close\r\nContent-Length: {}\r\n",
        payload.len()
    );
    for (name, value) in headers {
        request.push_str(&format!("{name}: {value}\r\n"));
    }
    request.push_str("\r\n");
    transport
        .write_all(request.as_bytes())
        .and_then(|_| transport.write_all(payload))
        .and_then(|_| transport.flush())
        .map_err(|e| format!("发送请求失败: {e}"))?;
    let mut raw = Vec::new();
    let mut buf = [0u8; 8192];
    let header_end;
    loop {
        let n = transport
            .read(&mut buf)
            .map_err(|e| format!("读取响应失败: {e}"))?;
        if n == 0 {
            return Err("连接提前关闭".into());
        }
        raw.extend_from_slice(&buf[..n]);
        if let Some(pos) = find_bytes(&raw, b"\r\n\r\n") {
            header_end = pos + 4;
            break;
        }
        if raw.len() > 64 * 1024 {
            return Err("响应头过大".into());
        }
    }
    let header_text = String::from_utf8_lossy(&raw[..header_end]).into_owned();
    let mut lines = header_text.split("\r\n");
    let status_line = lines.next().unwrap_or_default();
    let status: u16 = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .ok_or("响应状态行无效")?;
    let mut content_length: Option<usize> = None;
    let mut chunked = false;
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let name = name.trim().to_ascii_lowercase();
        let value = value.trim();
        if name == "content-length" {
            content_length = value.parse().ok();
        } else if name == "transfer-encoding" && value.to_ascii_lowercase().contains("chunked") {
            chunked = true;
        }
    }
    let mut body_bytes = raw[header_end..].to_vec();
    if let Some(length) = content_length {
        if length > max_response {
            return Err("响应过大".into());
        }
        while body_bytes.len() < length {
            let n = transport
                .read(&mut buf)
                .map_err(|e| format!("读取响应失败: {e}"))?;
            if n == 0 {
                return Err("响应不完整".into());
            }
            body_bytes.extend_from_slice(&buf[..n]);
        }
        body_bytes.truncate(length);
    } else if chunked {
        body_bytes = decode_chunked(&body_bytes, &mut *transport)?;
    } else {
        loop {
            let n = transport
                .read(&mut buf)
                .map_err(|e| format!("读取响应失败: {e}"))?;
            if n == 0 {
                break;
            }
            body_bytes.extend_from_slice(&buf[..n]);
            if body_bytes.len() > max_response {
                return Err("响应过大".into());
            }
        }
    }
    let cert_fingerprint = captured.lock().ok().and_then(|g| g.clone());
    Ok(ClientResponse {
        status,
        body: body_bytes,
        cert_fingerprint,
    })
}

fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

fn decode_chunked(initial: &[u8], transport: &mut dyn Read) -> Result<Vec<u8>, String> {
    let mut data = initial.to_vec();
    let mut out = Vec::new();
    let mut pos = 0;
    loop {
        while find_bytes(&data[pos..], b"\r\n").is_none() {
            let mut buf = [0u8; 4096];
            let n = transport.read(&mut buf).map_err(|e| e.to_string())?;
            if n == 0 {
                return Err("分块响应不完整".into());
            }
            data.extend_from_slice(&buf[..n]);
        }
        let line_end = pos + find_bytes(&data[pos..], b"\r\n").unwrap();
        let line = String::from_utf8_lossy(&data[pos..line_end]);
        let size = usize::from_str_radix(line.split(';').next().unwrap_or("").trim(), 16)
            .map_err(|_| "分块长度无效")?;
        pos = line_end + 2;
        if size == 0 {
            break;
        }
        while data.len() < pos + size + 2 {
            let mut buf = [0u8; 4096];
            let n = transport.read(&mut buf).map_err(|e| e.to_string())?;
            if n == 0 {
                return Err("分块响应不完整".into());
            }
            data.extend_from_slice(&buf[..n]);
        }
        out.extend_from_slice(&data[pos..pos + size]);
        pos += size + 2;
    }
    Ok(out)
}

fn serve_connection(
    stream: TcpStream,
    config: Arc<ServerConfig>,
    handler: Handler,
) -> Result<(), String> {
    stream.set_nonblocking(false).ok();
    stream.set_read_timeout(Some(Duration::from_secs(120))).ok();
    stream
        .set_write_timeout(Some(Duration::from_secs(120)))
        .ok();
    let peer_ip = stream
        .peer_addr()
        .map(|a| a.ip())
        .unwrap_or(IpAddr::V4(std::net::Ipv4Addr::LOCALHOST));
    let conn = ServerConnection::new(config).map_err(|e| e.to_string())?;
    let mut tls = StreamOwned::new(conn, stream);
    let mut raw = Vec::new();
    let mut buf = [0u8; 8192];
    let header_end;
    loop {
        let n = tls.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            return Err("连接关闭".into());
        }
        raw.extend_from_slice(&buf[..n]);
        if let Some(pos) = find_bytes(&raw, b"\r\n\r\n") {
            header_end = pos + 4;
            break;
        }
        if raw.len() > 32 * 1024 {
            return Err("请求头过大".into());
        }
    }
    let header_text = String::from_utf8_lossy(&raw[..header_end]).into_owned();
    let mut lines = header_text.split("\r\n");
    let request_line = lines.next().unwrap_or_default();
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or_default().to_string();
    let target = parts.next().unwrap_or_default().to_string();
    let (path, query) = match target.split_once('?') {
        Some((p, q)) => (p.to_string(), q.to_string()),
        None => (target.clone(), String::new()),
    };
    let mut content_length = 0usize;
    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            if name.trim().eq_ignore_ascii_case("content-length") {
                content_length = value.trim().parse().unwrap_or(0);
            }
        }
    }
    let limit = match path.as_str() {
        "/api/localsend/v2/prepare-upload" => MAX_PREPARE_BODY,
        "/api/localsend/v2/register" => MAX_REGISTER_BODY,
        "/api/localsend/v2/upload" => MAX_BODY,
        _ => 64 * 1024,
    };
    if content_length > limit {
        write_response(&mut tls, 413, "{}")?;
        return Ok(());
    }
    let mut body = raw[header_end..].to_vec();
    while body.len() < content_length {
        let n = tls.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&buf[..n]);
    }
    body.truncate(content_length);
    let (status, response_body) = handler.dispatch(HttpRequest {
        method,
        path,
        query,
        body,
        peer_ip,
    });
    write_response(&mut tls, status, &response_body)
}

fn write_response(
    tls: &mut StreamOwned<ServerConnection, TcpStream>,
    status: u16,
    body: &str,
) -> Result<(), String> {
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        409 => "Conflict",
        412 => "Precondition Failed",
        413 => "Payload Too Large",
        422 => "Unprocessable Entity",
        500 => "Internal Server Error",
        _ => "Status",
    };
    let response = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    tls.write_all(response.as_bytes())
        .and_then(|_| tls.flush())
        .map_err(|e| e.to_string())
}

// ---------- 小工具 ----------

fn validate_ip(address: &str) -> Result<IpAddr, AppError> {
    let trimmed = address.trim().trim_matches(|c| c == '[' || c == ']');
    let ip: IpAddr = trimmed
        .parse()
        .map_err(|_| AppError::new(ErrorCode::InvalidPath, "请输入有效的 IP 地址"))?;
    let invalid = match ip {
        IpAddr::V4(v4) => v4.is_unspecified() || v4.is_broadcast() || v4.is_multicast(),
        IpAddr::V6(v6) => v6.is_unspecified() || v6.is_multicast(),
    };
    if invalid {
        return Err(AppError::new(
            ErrorCode::InvalidPath,
            "请输入有效的 IP 地址",
        ));
    }
    Ok(ip)
}

fn format_host(ip: IpAddr) -> String {
    match ip {
        IpAddr::V4(v4) => v4.to_string(),
        IpAddr::V6(v6) => format!("[{v6}]"),
    }
}

fn percent_encode(input: &str) -> String {
    input
        .bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

fn parse_query(query: &str) -> HashMap<String, String> {
    query
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .map(|(k, v)| (percent_decode(k), percent_decode(v)))
        .collect()
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(v) = u8::from_str_radix(&input[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn random_hex(bytes: usize) -> String {
    let mut out = String::new();
    let mut counter = 0u64;
    while out.len() < bytes * 2 {
        let seed = format!("{}-{}-{}", now_nanos(), std::process::id(), counter);
        out.push_str(&hex(&Sha256::digest(seed.as_bytes())));
        counter += 1;
    }
    out.truncate(bytes * 2);
    out
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn now_nanos() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0)
}

fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
}

fn hostname() -> String {
    std::env::var("HOSTNAME")
        .ok()
        .filter(|s| !s.is_empty())
        .or_else(|| {
            std::process::Command::new("/bin/hostname")
                .output()
                .ok()
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        })
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Mac".into())
}

#[cfg(test)]
mod upload_tests {
    use super::unique_upload_target;

    #[test]
    fn unique_upload_target_avoids_overwriting_existing_file() {
        let dir =
            std::env::temp_dir().join(format!("finder-rust-upload-uniq-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let existing = dir.join("photo.png");
        std::fs::write(&existing, b"old").unwrap();

        let next = unique_upload_target(existing.clone());
        assert_ne!(next, existing);
        assert_eq!(next, dir.join("photo (1).png"));
        assert_eq!(std::fs::read(&existing).unwrap(), b"old");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
