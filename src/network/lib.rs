use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use std::sync::Arc;

use contracts::{
    AppError, ErrorCode, MountInfo, NetworkLocation, NetworkMountAddress, NetworkServer,
    NetworkService, RemoteServiceType, SettingsStore, SftpConnectionRequest, SftpEntry,
};
use sha2::{Digest, Sha256};
use ssh2::{OpenFlags, OpenType, Session};

const LOCATIONS_KEY: &str = "network_locations_v1";

pub struct NetworkManager {
    settings: Arc<dyn SettingsStore>,
    mount_root: PathBuf,
}

impl NetworkManager {
    pub fn new(settings: Arc<dyn SettingsStore>) -> Self {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        Self {
            settings,
            mount_root: home.join("Library/Application Support/Finder-Rust/mounts"),
        }
    }

    fn load_locations(&self) -> Result<Vec<NetworkLocation>, AppError> {
        match self.settings.get_setting(LOCATIONS_KEY)? {
            Some(json) => serde_json::from_str(&json)
                .map_err(|e| AppError::new(ErrorCode::Internal, format!("网络位置数据损坏: {e}"))),
            None => Ok(Vec::new()),
        }
    }

    fn store_locations(
        &self,
        locations: &[NetworkLocation],
    ) -> Result<Vec<NetworkLocation>, AppError> {
        let json = serde_json::to_string(locations)
            .map_err(|e| AppError::new(ErrorCode::Internal, e.to_string()))?;
        self.settings.set_setting(LOCATIONS_KEY, &json)?;
        Ok(locations.to_vec())
    }

    fn mount_point(&self, address: &NetworkMountAddress) -> PathBuf {
        let slug: String = format!("{}-{}", address.host, address.share)
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '-' || c == '.' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        self.mount_root.join(slug)
    }

    fn sftp_session(&self, request: &SftpConnectionRequest) -> Result<Session, AppError> {
        let addr = (request.host.as_str(), request.port)
            .to_socket_addrs()
            .map_err(|e| {
                AppError::new(ErrorCode::Io, format!("无法解析主机 {}: {e}", request.host))
            })?
            .next()
            .ok_or_else(|| AppError::new(ErrorCode::NotFound, "找不到目标地址"))?;
        let tcp = TcpStream::connect_timeout(&addr, Duration::from_secs(10))
            .map_err(|e| AppError::new(ErrorCode::Io, format!("连接失败: {e}")))?;
        tcp.set_read_timeout(Some(Duration::from_secs(30))).ok();
        let mut session =
            Session::new().map_err(|e| AppError::new(ErrorCode::Internal, e.to_string()))?;
        session.set_tcp_stream(tcp);
        session
            .handshake()
            .map_err(|e| AppError::new(ErrorCode::Io, format!("SSH 握手失败: {e}")))?;
        let (key, _) = session
            .host_key()
            .ok_or_else(|| AppError::new(ErrorCode::Internal, "服务器没有提供主机密钥"))?;
        let actual = fingerprint(key);
        let expected = request
            .host_key_fingerprint
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                AppError::new(
                    ErrorCode::PermissionDenied,
                    format!("首次连接需要确认主机指纹: {actual}"),
                )
                .with_details(actual.clone())
            })?;
        if !fingerprint_matches(key, expected) {
            return Err(AppError::new(
                ErrorCode::PermissionDenied,
                format!("主机指纹不匹配，期望 {expected}，实际 {actual}"),
            ));
        }
        let authenticated = if let Some(password) = &request.password {
            session.userauth_password(&request.username, password)
        } else if let Some(key_path) = &request.private_key_path {
            session.userauth_pubkey_file(
                &request.username,
                None,
                Path::new(key_path),
                request.key_passphrase.as_deref(),
            )
        } else {
            return Err(AppError::new(ErrorCode::PermissionDenied, "缺少密码或私钥"));
        };
        authenticated
            .map_err(|e| AppError::new(ErrorCode::PermissionDenied, format!("认证失败: {e}")))?;
        if !session.authenticated() {
            return Err(AppError::new(ErrorCode::PermissionDenied, "认证未通过"));
        }
        Ok(session)
    }
}

fn sha256(key: &[u8]) -> [u8; 32] {
    Sha256::digest(key).into()
}

fn fingerprint(key: &[u8]) -> String {
    format!("SHA256:{}", base64(&sha256(key)))
}

fn fingerprint_matches(key: &[u8], expected: &str) -> bool {
    let expected = expected.trim();
    let digest = sha256(key);
    if let Some(rest) = expected.strip_prefix("SHA256:") {
        return base64(&digest) == rest.trim_end_matches('=');
    }
    let hex: String = expected
        .chars()
        .filter(|c| *c != ':')
        .collect::<String>()
        .to_ascii_lowercase();
    let hex_digest: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    hex == hex_digest || base64(&digest) == expected.trim_end_matches('=')
}

fn base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        out.push(TABLE[(b[0] >> 2) as usize] as char);
        out.push(TABLE[(((b[0] & 0x03) << 4) | (b[1] >> 4)) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[(((b[1] & 0x0f) << 2) | (b[2] >> 6)) as usize] as char);
        }
        if chunk.len() > 2 {
            out.push(TABLE[(b[2] & 0x3f) as usize] as char);
        }
    }
    out
}

fn default_port(service: RemoteServiceType) -> u16 {
    match service {
        RemoteServiceType::Sftp => 22,
        RemoteServiceType::Smb => 445,
        RemoteServiceType::WebDav => 80,
    }
}

fn parse_service(scheme: &str) -> Option<(RemoteServiceType, bool)> {
    match scheme.to_ascii_lowercase().as_str() {
        "smb" | "cifs" => Some((RemoteServiceType::Smb, false)),
        "webdav" | "webdavs" | "dav" | "davs" | "https" => Some((RemoteServiceType::WebDav, true)),
        "http" => Some((RemoteServiceType::WebDav, false)),
        _ => None,
    }
}

fn encode_smb_credential(input: &str) -> String {
    input
        .bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~' | b';') {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

fn has_control(input: &str) -> bool {
    input.chars().any(|c| c.is_control())
}

fn validate_segments(path: &str, webdav: bool) -> Result<(), AppError> {
    for segment in path.split('/') {
        if segment.is_empty() {
            continue;
        }
        let decoded = percent_decode(segment);
        if decoded == "." || decoded == ".." || has_control(&decoded) || decoded.contains('\\') {
            return Err(AppError::new(
                ErrorCode::InvalidPath,
                if webdav {
                    "请输入有效的 HTTP 或 HTTPS WebDAV 地址，不要包含账号、密码、查询参数或父目录片段。"
                } else {
                    "请输入有效的 SMB 地址，不要在地址中包含账号、密码或查询参数。"
                },
            ));
        }
    }
    Ok(())
}

/// 解析 `smb://user:pass@host/share`、`//host/share`、`https://host:port/path` 这类地址。
fn parse_address(input: &str) -> Result<NetworkMountAddress, AppError> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(AppError::new(ErrorCode::InvalidPath, "地址为空"));
    }
    if has_control(trimmed) || trimmed.contains('\\') {
        return Err(AppError::new(ErrorCode::InvalidPath, "地址包含无效字符"));
    }
    if trimmed.contains('?') || trimmed.contains('#') {
        return Err(AppError::new(
            ErrorCode::InvalidPath,
            "地址不能包含查询参数或片段",
        ));
    }
    let (service, rest, secure) = if let Some((scheme, rest)) = trimmed.split_once("://") {
        let (service, secure) = parse_service(scheme).ok_or_else(|| {
            AppError::new(
                ErrorCode::Unsupported,
                format!("不支持的挂载协议: {scheme}"),
            )
        })?;
        (service, rest, secure)
    } else if let Some(rest) = trimmed.strip_prefix("//") {
        (RemoteServiceType::Smb, rest, false)
    } else {
        return Err(AppError::new(
            ErrorCode::InvalidPath,
            "地址需要以 smb://、webdav://、https:// 或 // 开头",
        ));
    };
    let (authority, path) = match rest.split_once('/') {
        Some((a, p)) => (a, p.trim_matches('/').to_string()),
        None => (rest, String::new()),
    };
    if path.is_empty() {
        return Err(AppError::new(
            ErrorCode::InvalidPath,
            "地址缺少共享名或路径",
        ));
    }
    let webdav = service == RemoteServiceType::WebDav;
    validate_segments(&path, webdav)?;
    if webdav && authority.contains('@') {
        return Err(AppError::new(
            ErrorCode::InvalidPath,
            "请输入有效的 HTTP 或 HTTPS WebDAV 地址，不要包含账号、密码、查询参数或父目录片段。",
        ));
    }
    let (credentials, host_port) = if webdav {
        (None, authority)
    } else {
        match authority.rsplit_once('@') {
            Some((c, h)) => (Some(c), h),
            None => (None, authority),
        }
    };
    let (username, password) = match credentials {
        Some(c) => match c.split_once(':') {
            Some((u, p)) => (Some(percent_decode(u)), Some(percent_decode(p))),
            None => (Some(percent_decode(c)), None),
        },
        None => (None, None),
    };
    if let Some(user) = &username {
        if user.is_empty() || user.contains('@') || user.contains('/') || user.contains('\\') {
            return Err(AppError::new(
                ErrorCode::InvalidPath,
                "请输入有效的 SMB 地址，不要在地址中包含账号、密码或查询参数。",
            ));
        }
    }
    let (host, port) = if host_port.starts_with('[') {
        let end = host_port
            .find(']')
            .ok_or_else(|| AppError::new(ErrorCode::InvalidPath, "IPv6 地址格式不正确"))?;
        let host = host_port[1..end].to_string();
        let tail = &host_port[end + 1..];
        if !tail.is_empty() && !tail.starts_with(':') {
            return Err(AppError::new(ErrorCode::InvalidPath, "IPv6 地址格式不正确"));
        }
        let port = tail.strip_prefix(':').map(parse_port).transpose()?;
        (host, port)
    } else if let Some((h, p)) = host_port.rsplit_once(':') {
        if p.chars().all(|c| c.is_ascii_digit()) && !p.is_empty() {
            (h.to_string(), Some(parse_port(p)?))
        } else if host_port.starts_with(':') {
            return Err(AppError::new(ErrorCode::InvalidPath, "地址缺少主机名"));
        } else {
            (host_port.to_string(), None)
        }
    } else {
        (host_port.to_string(), None)
    };
    if host.is_empty()
        || host.contains('@')
        || host.contains('/')
        || host.chars().any(char::is_whitespace)
    {
        return Err(AppError::new(ErrorCode::InvalidPath, "地址缺少主机名"));
    }
    let scheme = match (service, secure) {
        (RemoteServiceType::Smb, _) => "smb",
        (RemoteServiceType::WebDav, true) => "https",
        _ => "http",
    };
    let mut url = format!("{scheme}://");
    if let Some(user) = &username {
        url.push_str(&encode_smb_credential(user));
        if let Some(pw) = &password {
            url.push(':');
            url.push_str(&encode_smb_credential(pw));
        }
        url.push('@');
    }
    if host.contains(':') {
        url.push_str(&format!("[{host}]"));
    } else {
        url.push_str(&host);
    }
    if let Some(port) = port {
        url.push_str(&format!(":{port}"));
    }
    url.push('/');
    url.push_str(&path);
    Ok(NetworkMountAddress {
        service,
        host,
        port,
        share: path,
        username,
        password,
        url,
    })
}

fn parse_port(raw: &str) -> Result<u16, AppError> {
    let port: u16 = raw
        .parse()
        .map_err(|_| AppError::new(ErrorCode::InvalidPath, "端口须为 1–65535"))?;
    if port == 0 {
        return Err(AppError::new(ErrorCode::InvalidPath, "端口须为 1–65535"));
    }
    Ok(port)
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

fn command_output(mut cmd: Command) -> Result<String, AppError> {
    let out = cmd
        .stdin(Stdio::null())
        .output()
        .map_err(|e| AppError::new(ErrorCode::Io, format!("无法执行系统命令: {e}")))?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    if out.status.success() {
        Ok(stdout.into_owned())
    } else {
        let message = stderr.trim();
        Err(AppError::new(
            ErrorCode::Io,
            if message.is_empty() {
                "系统命令执行失败".to_string()
            } else {
                message.to_string()
            },
        ))
    }
}

/// 解析 `/sbin/mount` 的输出，挑出 SMB 和 WebDAV 挂载。
pub fn parse_mounts(text: &str) -> Vec<MountInfo> {
    let mut mounts = Vec::new();
    for line in text.lines() {
        let Some((remote, rest)) = line.split_once(" on ") else {
            continue;
        };
        let Some((mount_point, kind)) = rest.rsplit_once(" (") else {
            continue;
        };
        let service = if kind.starts_with("smbfs") {
            RemoteServiceType::Smb
        } else if kind.starts_with("webdav") {
            RemoteServiceType::WebDav
        } else {
            continue;
        };
        mounts.push(MountInfo {
            remote: remote.trim().to_string(),
            mount_point: mount_point.trim().to_string(),
            service,
        });
    }
    mounts
}

/// 解析 `dns-sd -B` 的浏览输出。返回 (实例名, 服务类型)。
pub fn parse_browse(text: &str, service: RemoteServiceType) -> Vec<String> {
    let mut names = Vec::new();
    for line in text.lines() {
        let tokens: Vec<&str> = line.split_whitespace().collect();
        if tokens.len() < 7 || (tokens[1] != "Add" && tokens[1] != "Add.") {
            continue;
        }
        let name = tokens[6..].join(" ");
        if !names.contains(&name) {
            names.push(name);
        }
    }
    let _ = service;
    names
}

/// 解析 `dns-sd -L` 的解析输出，取出主机名与端口。
pub fn parse_resolve(text: &str) -> Option<(String, Option<u16>)> {
    for line in text.lines() {
        let Some((_, after)) = line.split_once("can be reached at ") else {
            continue;
        };
        let target = after.split_whitespace().next()?;
        let (host, port) = match target.rsplit_once(':') {
            Some((h, p)) => (h.trim_end_matches('.').to_string(), p.parse::<u16>().ok()),
            None => (target.trim_end_matches('.').to_string(), None),
        };
        if !host.is_empty() {
            return Some((host, port));
        }
    }
    None
}

fn run_with_timeout(cmd: &mut Command, timeout: Duration) -> String {
    let Ok(mut child) = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    else {
        return String::new();
    };
    let start = Instant::now();
    while start.elapsed() < timeout {
        if let Ok(Some(_)) = child.try_wait() {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let _ = child.kill();
    let Ok(out) = child.wait_with_output() else {
        return String::new();
    };
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// 60 秒内未完成即终止，避免系统挂载命令卡住界面线程。
fn command_output_timeout(mut cmd: Command, timeout: Duration) -> Result<String, AppError> {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd
        .spawn()
        .map_err(|e| AppError::new(ErrorCode::Io, format!("无法执行系统命令: {e}")))?;
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if start.elapsed() < timeout => {
                std::thread::sleep(Duration::from_millis(50));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(AppError::new(
                    ErrorCode::Io,
                    "系统未能及时完成挂载。请重试或使用系统连接。",
                ));
            }
        }
    }
    let out = child
        .wait_with_output()
        .map_err(|e| AppError::new(ErrorCode::Io, e.to_string()))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        let stderr = String::from_utf8_lossy(&out.stderr);
        Err(AppError::new(
            ErrorCode::Io,
            if stderr.trim().is_empty() {
                "系统命令执行失败".to_string()
            } else {
                stderr.trim().to_string()
            },
        ))
    }
}

fn strip_url_credentials(url: &str) -> String {
    let Some((scheme, rest)) = url.split_once("://") else {
        return url.to_string();
    };
    match rest.rsplit_once('@') {
        Some((_, host)) => format!("{scheme}://{host}"),
        None => url.to_string(),
    }
}

/// HTTPS WebDAV 挂载前探测：不发送账号，拒绝重定向并区分 TLS 连接失败。
fn webdav_preflight(url: &str) -> Result<(), AppError> {
    let probe = strip_url_credentials(url);
    let output = Command::new("/usr/bin/curl")
        .args([
            "-sS",
            "-o",
            "/dev/null",
            "-w",
            "%{http_code}",
            "--max-redirs",
            "0",
            "--connect-timeout",
            "10",
            "--max-time",
            "20",
            "-X",
            "OPTIONS",
            &probe,
        ])
        .stdin(Stdio::null())
        .output()
        .map_err(|_| {
            AppError::new(
                ErrorCode::Io,
                "无法验证服务器的 HTTPS 连接，请检查证书、地址和网络。",
            )
        })?;
    if !output.status.success() {
        return Err(AppError::new(
            ErrorCode::Io,
            "无法验证服务器的 HTTPS 连接，请检查证书、地址和网络。",
        ));
    }
    let code = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if code.starts_with('3') {
        return Err(AppError::new(
            ErrorCode::Io,
            "WebDAV 地址发生重定向，请直接填写服务器的最终 HTTPS 地址。",
        ));
    }
    Ok(())
}

/// 判断已有挂载是否与目标地址指向同一共享，避免重复挂载。
fn mount_matches(remote: &str, address: &NetworkMountAddress) -> bool {
    let remote = remote.trim();
    match address.service {
        RemoteServiceType::Smb => {
            let rest = remote
                .strip_prefix("smb://")
                .or_else(|| remote.strip_prefix("//"))
                .unwrap_or(remote);
            let rest = rest.rsplit_once('@').map(|(_, r)| r).unwrap_or(rest);
            let (host_port, path) = rest.split_once('/').unwrap_or((rest, ""));
            let host = host_port
                .trim_start_matches('[')
                .split(']')
                .next()
                .unwrap_or(host_port)
                .split(':')
                .next()
                .unwrap_or(host_port);
            host.eq_ignore_ascii_case(&address.host)
                && path.trim_matches('/') == address.share.trim_matches('/')
        }
        RemoteServiceType::WebDav => {
            let strip = |value: &str| {
                let value = strip_url_credentials(value);
                let (scheme, rest) = value.split_once("://").unwrap_or(("https", &value));
                let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
                let host = authority
                    .trim_start_matches('[')
                    .split(']')
                    .next()
                    .unwrap_or(authority)
                    .split(':')
                    .next()
                    .unwrap_or(authority)
                    .to_ascii_lowercase();
                let port = authority
                    .rsplit_once(':')
                    .and_then(|(_, p)| p.parse::<u16>().ok())
                    .unwrap_or(if scheme.eq_ignore_ascii_case("https") {
                        443
                    } else {
                        80
                    });
                (host, port, path.trim_matches('/').to_string())
            };
            let a = strip(remote);
            let b = strip(&address.url);
            a == b
        }
        RemoteServiceType::Sftp => false,
    }
}

fn merge_servers(servers: Vec<NetworkServer>) -> Vec<NetworkServer> {
    let mut merged: Vec<NetworkServer> = Vec::new();
    for server in servers {
        if let Some(existing) = merged.iter_mut().find(|item| {
            item.service == server.service
                && item.port == server.port
                && item.host.eq_ignore_ascii_case(&server.host)
        }) {
            if existing.name.is_empty() {
                existing.name = server.name;
            }
            continue;
        }
        merged.push(server);
    }
    merged
}

impl NetworkService for NetworkManager {
    fn parse_mount_address(&self, input: &str) -> Result<NetworkMountAddress, AppError> {
        parse_address(input)
    }

    fn mount(&self, input: &str) -> Result<MountInfo, AppError> {
        let address = parse_address(input)?;
        if address.service == RemoteServiceType::Sftp {
            return Err(AppError::new(
                ErrorCode::Unsupported,
                "SFTP 不需要系统挂载，请直接连接",
            ));
        }
        if let Some(existing) = self
            .list_mounts()
            .into_iter()
            .find(|mount| mount_matches(&mount.remote, &address))
        {
            return Ok(existing);
        }
        if address.service == RemoteServiceType::WebDav && address.url.starts_with("https://") {
            webdav_preflight(&address.url)?;
        }
        let mount_point = self.mount_point(&address);
        std::fs::create_dir_all(&mount_point)
            .map_err(|e| AppError::new(ErrorCode::Io, format!("无法创建挂载点: {e}")))?;
        let mount_point_str = mount_point.to_string_lossy().into_owned();
        match address.service {
            RemoteServiceType::Smb => {
                let creds = match (&address.username, &address.password) {
                    (Some(u), Some(p)) => {
                        format!("{}:{}@", encode_smb_credential(u), encode_smb_credential(p))
                    }
                    (Some(u), None) => format!("{}@", encode_smb_credential(u)),
                    _ => String::new(),
                };
                let host = if address.host.contains(':') {
                    format!("[{}]", address.host)
                } else {
                    address.host.clone()
                };
                let remote = format!("//{creds}{host}/{}", address.share);
                let mut cmd = Command::new("/sbin/mount_smbfs");
                cmd.arg(remote).arg(&mount_point_str);
                command_output_timeout(cmd, Duration::from_secs(60))?;
            }
            RemoteServiceType::WebDav => {
                let mut url = address.url.clone();
                if let Some(port) = address.port {
                    let scheme_end = url.find("://").map(|i| i + 3).unwrap_or(0);
                    let rest = &url[scheme_end..];
                    if !rest.split('/').next().unwrap_or("").contains(':') {
                        url = format!(
                            "{}{}:{port}{}",
                            &url[..scheme_end],
                            rest.split('/').next().unwrap_or(""),
                            &rest[rest.find('/').unwrap_or(rest.len())..]
                        );
                    }
                }
                let mut cmd = Command::new("/sbin/mount_webdav");
                cmd.arg(&url).arg(&mount_point_str);
                command_output_timeout(cmd, Duration::from_secs(60))?;
            }
            RemoteServiceType::Sftp => unreachable!(),
        }
        Ok(MountInfo {
            remote: address.url,
            mount_point: mount_point_str,
            service: address.service,
        })
    }

    fn unmount(&self, mount_point: &str) -> Result<(), AppError> {
        let mut cmd = Command::new("/usr/sbin/diskutil");
        cmd.arg("unmount").arg(mount_point);
        if command_output(cmd).is_ok() {
            return Ok(());
        }
        let mut fallback = Command::new("/sbin/umount");
        fallback.arg(mount_point);
        command_output(fallback).map(|_| ())
    }

    fn list_mounts(&self) -> Vec<MountInfo> {
        let cmd = Command::new("/sbin/mount");
        command_output(cmd)
            .map(|text| parse_mounts(&text))
            .unwrap_or_default()
    }

    fn discover(&self, timeout_ms: u64) -> Vec<NetworkServer> {
        let timeout = Duration::from_millis(timeout_ms.clamp(200, 10_000));
        let services = [
            ("_smb._tcp", RemoteServiceType::Smb),
            ("_webdav._tcp", RemoteServiceType::WebDav),
            ("_sftp-ssh._tcp", RemoteServiceType::Sftp),
        ];
        let mut servers = Vec::new();
        for (service_type, service) in services {
            let mut browse = Command::new("/usr/bin/dns-sd");
            browse.arg("-B").arg(service_type).arg("local.");
            let output = run_with_timeout(&mut browse, timeout);
            for name in parse_browse(&output, service) {
                let mut resolve = Command::new("/usr/bin/dns-sd");
                resolve.arg("-L").arg(&name).arg(service_type).arg("local.");
                let resolved = run_with_timeout(&mut resolve, Duration::from_millis(1200));
                let (host, port) = parse_resolve(&resolved)
                    .unwrap_or_else(|| (format!("{}.local", name.replace(' ', "-")), None));
                let port = port.unwrap_or_else(|| default_port(service));
                servers.push(NetworkServer {
                    id: format!("{service_type}:{name}"),
                    name,
                    host,
                    port,
                    service,
                });
            }
        }
        merge_servers(servers)
    }

    fn sftp_host_fingerprint(&self, request: &SftpConnectionRequest) -> Result<String, AppError> {
        let mut request = request.clone();
        request.host_key_fingerprint = None;
        let addr = (request.host.as_str(), request.port)
            .to_socket_addrs()
            .map_err(|e| {
                AppError::new(ErrorCode::Io, format!("无法解析主机 {}: {e}", request.host))
            })?
            .next()
            .ok_or_else(|| AppError::new(ErrorCode::NotFound, "找不到目标地址"))?;
        let tcp = TcpStream::connect_timeout(&addr, Duration::from_secs(10))
            .map_err(|e| AppError::new(ErrorCode::Io, format!("连接失败: {e}")))?;
        let mut session =
            Session::new().map_err(|e| AppError::new(ErrorCode::Internal, e.to_string()))?;
        session.set_tcp_stream(tcp);
        session
            .handshake()
            .map_err(|e| AppError::new(ErrorCode::Io, format!("SSH 握手失败: {e}")))?;
        let (key, _) = session
            .host_key()
            .ok_or_else(|| AppError::new(ErrorCode::Internal, "服务器没有提供主机密钥"))?;
        Ok(fingerprint(key))
    }

    fn sftp_list(
        &self,
        request: &SftpConnectionRequest,
        path: &str,
    ) -> Result<Vec<SftpEntry>, AppError> {
        let session = self.sftp_session(request)?;
        let sftp = session
            .sftp()
            .map_err(|e| AppError::new(ErrorCode::Io, format!("无法打开 SFTP 会话: {e}")))?;
        let dir_path = Path::new(path);
        let entries = sftp
            .readdir(dir_path)
            .map_err(|e| AppError::new(ErrorCode::Io, format!("无法列出远程目录: {e}")))?;
        let mut out = Vec::new();
        for (remote_path, stat) in entries {
            let name = remote_path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            if name.is_empty() || name == "." || name == ".." {
                continue;
            }
            out.push(SftpEntry {
                name,
                path: remote_path.to_string_lossy().into_owned(),
                is_dir: stat.is_dir(),
                size: stat.size.unwrap_or(0),
            });
        }
        out.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then_with(|| a.name.cmp(&b.name)));
        Ok(out)
    }

    fn sftp_read(&self, request: &SftpConnectionRequest, path: &str) -> Result<Vec<u8>, AppError> {
        let session = self.sftp_session(request)?;
        let sftp = session
            .sftp()
            .map_err(|e| AppError::new(ErrorCode::Io, format!("无法打开 SFTP 会话: {e}")))?;
        let mut file = sftp
            .open(Path::new(path))
            .map_err(|e| AppError::new(ErrorCode::Io, format!("无法打开远程文件: {e}")))?;
        let mut data = Vec::new();
        file.read_to_end(&mut data)
            .map_err(|e| AppError::new(ErrorCode::Io, format!("读取远程文件失败: {e}")))?;
        Ok(data)
    }

    fn sftp_write(
        &self,
        request: &SftpConnectionRequest,
        path: &str,
        data: &[u8],
    ) -> Result<(), AppError> {
        let session = self.sftp_session(request)?;
        let sftp = session
            .sftp()
            .map_err(|e| AppError::new(ErrorCode::Io, format!("无法打开 SFTP 会话: {e}")))?;
        let mut file = sftp
            .open_mode(Path::new(path), OpenFlags::TRUNCATE, 0o644, OpenType::File)
            .map_err(|e| AppError::new(ErrorCode::Io, format!("无法写入远程文件: {e}")))?;
        file.write_all(data)
            .map_err(|e| AppError::new(ErrorCode::Io, format!("写入远程文件失败: {e}")))?;
        file.flush()
            .map_err(|e| AppError::new(ErrorCode::Io, format!("写入远程文件失败: {e}")))?;
        Ok(())
    }

    fn list_locations(&self) -> Result<Vec<NetworkLocation>, AppError> {
        self.load_locations()
    }

    fn save_location(&self, location: NetworkLocation) -> Result<Vec<NetworkLocation>, AppError> {
        if location.id.trim().is_empty() || location.input.trim().is_empty() {
            return Err(AppError::new(
                ErrorCode::InvalidPath,
                "网络位置缺少编号或地址",
            ));
        }
        parse_address(&location.input)?;
        let mut locations = self.load_locations()?;
        match locations.iter_mut().find(|l| l.id == location.id) {
            Some(existing) => *existing = location,
            None => locations.push(location),
        }
        self.store_locations(&locations)
    }

    fn delete_location(&self, id: &str) -> Result<Vec<NetworkLocation>, AppError> {
        let mut locations = self.load_locations()?;
        locations.retain(|l| l.id != id);
        self.store_locations(&locations)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fingerprint_accepts_sha256_and_hex_formats() {
        let key = b"host-key-bytes";
        let fp = fingerprint(key);
        assert!(fp.starts_with("SHA256:"));
        assert!(fingerprint_matches(key, &fp));
        assert!(fingerprint_matches(key, fp.trim_start_matches("SHA256:")));
        let hex_fp: String = sha256(key).iter().map(|b| format!("{b:02x}")).collect();
        let colon_hex: String = sha256(key)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<Vec<_>>()
            .join(":");
        assert!(fingerprint_matches(key, &hex_fp));
        assert!(fingerprint_matches(key, &colon_hex.to_uppercase()));
        assert!(!fingerprint_matches(key, "SHA256:wrong"));
        assert!(!fingerprint_matches(b"other-key", &fp));
    }

    #[test]
    fn mount_matching_ignores_credentials_and_scheme() {
        let smb = parse_address("smb://alice:pw@nas.local/share/docs").unwrap();
        assert!(mount_matches("//bob@nas.local/share/docs", &smb));
        assert!(!mount_matches("//nas.local/share/other", &smb));
        let dav = parse_address("https://files.example.com:8443/dav/home").unwrap();
        assert!(mount_matches(
            "https://files.example.com:8443/dav/home/",
            &dav
        ));
        assert!(!mount_matches(
            "https://files.example.com:8443/dav/other",
            &dav
        ));
        assert!(mount_matches(
            "http://files.example.com/dav/home",
            &parse_address("http://files.example.com/dav/home").unwrap()
        ));
    }

    #[test]
    fn webdav_rejects_userinfo_query_and_traversal() {
        assert_eq!(
            parse_address("webdav://bob@files.example.com/dav")
                .unwrap_err()
                .code,
            ErrorCode::InvalidPath
        );
        assert_eq!(
            parse_address("https://files.example.com/dav?x=1")
                .unwrap_err()
                .code,
            ErrorCode::InvalidPath
        );
        assert_eq!(
            parse_address("https://files.example.com/dav/%2e%2e/etc")
                .unwrap_err()
                .code,
            ErrorCode::InvalidPath
        );
        assert_eq!(
            parse_address("smb://host:0/share").unwrap_err().code,
            ErrorCode::InvalidPath
        );
        assert_eq!(
            parse_address("smb://host/share/../x").unwrap_err().code,
            ErrorCode::InvalidPath
        );
        let dav = parse_address("https://files.example.com/dav").unwrap();
        assert_eq!(dav.url, "https://files.example.com/dav");
    }

    #[test]
    fn merge_servers_dedupes_same_endpoint() {
        let servers = vec![
            NetworkServer {
                id: "a".into(),
                name: "NAS".into(),
                host: "nas.local".into(),
                port: 445,
                service: RemoteServiceType::Smb,
            },
            NetworkServer {
                id: "b".into(),
                name: "NAS 2".into(),
                host: "NAS.local".into(),
                port: 445,
                service: RemoteServiceType::Smb,
            },
            NetworkServer {
                id: "c".into(),
                name: "NAS".into(),
                host: "nas.local".into(),
                port: 500,
                service: RemoteServiceType::Smb,
            },
        ];
        let merged = merge_servers(servers);
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0].name, "NAS");
    }
}
