use std::sync::{Arc, Mutex};

use contracts::{AppError, DeliveryService, ErrorCode, LocalSendDevice, SettingsStore};
use delivery::DeliveryManager;

struct MemSettings(Mutex<Vec<(String, String)>>);

impl SettingsStore for MemSettings {
    fn get_setting(&self, key: &str) -> Result<Option<String>, AppError> {
        Ok(self
            .0
            .lock()
            .unwrap()
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.clone()))
    }
    fn set_setting(&self, key: &str, value: &str) -> Result<(), AppError> {
        let mut guard = self.0.lock().unwrap();
        guard.retain(|(k, _)| k != key);
        guard.push((key.to_string(), value.to_string()));
        Ok(())
    }
    fn get_directory_preferences(&self, _path: &str) -> Result<Option<String>, AppError> {
        Ok(None)
    }
    fn save_directory_preferences(&self, _path: &str, _json: &str) -> Result<(), AppError> {
        Ok(())
    }
    fn remove_directory_preferences(&self, _path: &str) -> Result<(), AppError> {
        Ok(())
    }
}

fn temp_dir(tag: &str) -> std::path::PathBuf {
    let dir =
        std::env::temp_dir().join(format!("finder-rust-delivery-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn manager() -> DeliveryManager {
    DeliveryManager::new(Arc::new(MemSettings(Mutex::new(Vec::new()))))
}

#[test]
fn staging_round_trip() {
    let manager = manager();
    let entries = manager
        .add_staging(vec![
            "/tmp/a.txt".into(),
            "/tmp/b.txt".into(),
            "/tmp/a.txt".into(),
        ])
        .unwrap();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].name, "a.txt");
    let id = entries[0].id.clone();
    let updated = manager
        .update_staging(&id, Some("/tmp/moved.txt".into()))
        .unwrap();
    assert_eq!(
        updated[0].current_location.as_deref(),
        Some("/tmp/moved.txt")
    );
    let rest = manager.remove_staging(&id).unwrap();
    assert_eq!(rest.len(), 1);
    manager.clear_staging().unwrap();
    assert!(manager.list_staging().unwrap().is_empty());
}

#[test]
fn localsend_receive_and_send_round_trip() {
    let receive = temp_dir("recv");
    let send_dir = temp_dir("send");
    std::fs::create_dir_all(send_dir.join("folder/nested")).unwrap();
    std::fs::write(send_dir.join("folder/hello.txt"), b"hello localsend").unwrap();
    std::fs::write(send_dir.join("folder/nested/inner.txt"), b"inner").unwrap();
    let receiver = Arc::new(manager());
    receiver.localsend_set_enabled(true).unwrap();
    receiver
        .localsend_set_receive_directory(receive.to_str().unwrap())
        .unwrap();
    let status = receiver.localsend_start().unwrap();
    assert!(status.running);
    assert!(status.listening_port > 0);
    assert_eq!(status.fingerprint.len(), 64);

    let sender = Arc::new(manager());
    let connected = sender
        .localsend_connect("127.0.0.1", status.listening_port)
        .unwrap();
    assert_eq!(connected.protocol, "https");
    assert_eq!(connected.fingerprint, status.fingerprint);

    let device = connected.clone();
    let sender_clone = Arc::clone(&sender);
    let sender_paths = vec![send_dir.join("folder").to_string_lossy().into_owned()];
    let send_thread =
        std::thread::spawn(move || sender_clone.localsend_send(&device, sender_paths, None));
    // 等待接收确认请求，再确认接收。
    let mut pending = None;
    for _ in 0..100 {
        if let Some(request) = receiver.localsend_pending_incoming() {
            pending = Some(request);
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let request = pending.expect("应当出现接收确认请求");
    assert_eq!(request.files.len(), 2);
    receiver
        .localsend_respond_incoming(&request.id, true, None)
        .unwrap();
    let result = send_thread.join().unwrap().unwrap();
    assert_eq!(result.sent, 2);
    assert_eq!(
        std::fs::read(receive.join("folder/hello.txt")).unwrap(),
        b"hello localsend"
    );
    assert_eq!(
        std::fs::read(receive.join("folder/nested/inner.txt")).unwrap(),
        b"inner"
    );

    // 证书指纹不匹配时拒绝建立连接。
    let mut wrong = connected.clone();
    wrong.fingerprint = "b".repeat(64);
    let rejected = sender.localsend_send(
        &wrong,
        vec![send_dir
            .join("folder/hello.txt")
            .to_string_lossy()
            .into_owned()],
        None,
    );
    assert!(rejected.is_err());

    receiver.localsend_stop().unwrap();
    assert!(!receiver.localsend_status().running);
    assert_eq!(
        receiver
            .airdrop_send(vec!["/tmp/x".into()])
            .unwrap_err()
            .code,
        ErrorCode::Unsupported
    );
}

#[test]
fn localsend_rejects_invalid_addresses() {
    let manager = manager();
    for bad in [
        "0.0.0.0",
        "255.255.255.255",
        "224.0.0.1",
        "::",
        "ff02::1",
        "not-an-ip",
    ] {
        assert_eq!(
            manager.localsend_connect(bad, 53317).unwrap_err().code,
            ErrorCode::InvalidPath,
            "address {bad} should be rejected"
        );
    }
    assert_eq!(
        manager.localsend_connect("127.0.0.1", 0).unwrap_err().code,
        ErrorCode::InvalidPath
    );
}

#[test]
fn localsend_pin_prompt_and_wrong_pin_errors() {
    use std::io::{Read, Write};
    let dir = temp_dir("pin");
    let file = dir.join("payload.txt");
    std::fs::write(&file, b"pin payload").unwrap();

    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let seen = Arc::new(Mutex::new(Vec::<String>::new()));
    let seen_server = Arc::clone(&seen);
    let server = std::thread::spawn(move || {
        for _ in 0..3 {
            let (mut stream, _) = listener.accept().unwrap();
            let mut raw = Vec::new();
            let mut buf = [0u8; 1024];
            let header_end = loop {
                let n = stream.read(&mut buf).unwrap();
                if n == 0 {
                    break raw.len();
                }
                raw.extend_from_slice(&buf[..n]);
                if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
                    break pos + 4;
                }
            };
            let head = String::from_utf8_lossy(&raw[..header_end]).into_owned();
            let content_length = head
                .lines()
                .find_map(|line| {
                    let lower = line.to_ascii_lowercase();
                    lower
                        .strip_prefix("content-length:")
                        .and_then(|v| v.trim().parse::<usize>().ok())
                })
                .unwrap_or(0);
            let mut remaining = content_length.saturating_sub(raw.len().saturating_sub(header_end));
            while remaining > 0 {
                let n = stream.read(&mut buf).unwrap();
                if n == 0 {
                    break;
                }
                remaining = remaining.saturating_sub(n);
            }
            let request_line = head.lines().next().unwrap_or("").to_string();
            seen_server.lock().unwrap().push(request_line);
            stream
                .write_all(
                    b"HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                )
                .unwrap();
        }
    });

    let sender = manager();
    let device = LocalSendDevice {
        alias: "peer".into(),
        fingerprint: String::new(),
        address: "127.0.0.1".into(),
        port,
        protocol: "http".into(),
    };
    let paths = vec![file.to_string_lossy().into_owned()];

    let first = sender
        .localsend_send(&device, paths.clone(), None)
        .unwrap_err();
    assert_eq!(first.code, ErrorCode::PermissionDenied);
    assert!(first.message.contains("PIN 码"));

    let wrong = sender
        .localsend_send(&device, paths, Some("1234".into()))
        .unwrap_err();
    assert_eq!(wrong.code, ErrorCode::PermissionDenied);
    assert_eq!(wrong.message, "PIN 错误。");

    server.join().unwrap();
    let lines = seen.lock().unwrap();
    assert_eq!(lines.len(), 3);
    assert!(!lines[0].contains("pin="));
    assert!(!lines[1].contains("pin="));
    assert!(
        lines[2].contains("pin=1234"),
        "second attempt should send pin: {}",
        lines[2]
    );
}
