use std::sync::Arc;

use contracts::{
    AppError, ErrorCode, NetworkLocation, NetworkService, RemoteServiceType, SettingsStore,
    SftpConnectionRequest,
};
use std::sync::Mutex;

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

fn manager() -> NetworkManager {
    NetworkManager::new(Arc::new(MemSettings(Mutex::new(Vec::new()))))
}
use network::{parse_browse, parse_mounts, parse_resolve, NetworkManager};

#[test]
fn parses_mount_addresses() {
    let manager = manager();
    let smb = manager
        .parse_mount_address("smb://alice:s3cret@nas.local/share/docs")
        .unwrap();
    assert_eq!(smb.service, RemoteServiceType::Smb);
    assert_eq!(smb.host, "nas.local");
    assert_eq!(smb.share, "share/docs");
    assert_eq!(smb.username.as_deref(), Some("alice"));
    assert_eq!(smb.password.as_deref(), Some("s3cret"));
    assert_eq!(smb.url, "smb://alice:s3cret@nas.local/share/docs");

    let shorthand = manager.parse_mount_address("//10.0.0.5/public").unwrap();
    assert_eq!(shorthand.service, RemoteServiceType::Smb);
    assert_eq!(shorthand.share, "public");

    let webdav = manager
        .parse_mount_address("webdav://files.example.com:8080/dav/home")
        .unwrap();
    assert_eq!(webdav.service, RemoteServiceType::WebDav);
    assert_eq!(webdav.port, Some(8080));
    assert_eq!(webdav.share, "dav/home");
    assert_eq!(webdav.url, "https://files.example.com:8080/dav/home");

    assert_eq!(
        manager
            .parse_mount_address("ftp://host/x")
            .unwrap_err()
            .code,
        ErrorCode::Unsupported
    );
    assert_eq!(
        manager.parse_mount_address("smb://host").unwrap_err().code,
        ErrorCode::InvalidPath
    );
    assert_eq!(
        manager.mount("sftp://host/x").unwrap_err().code,
        ErrorCode::Unsupported
    );
}

#[test]
fn parses_system_mounts() {
    let text = "\
//alice@nas.local/share on /Volumes/share (smbfs, nodev, nosuid, mounted by alice)\n\
http://dav.example.com/ on /Users/alice/Library/Application Support/Finder-Rust/mounts/dav (webdav, nodev)\n\
/dev/disk3s1 on / (apfs, local)\n";
    let mounts = parse_mounts(text);
    assert_eq!(mounts.len(), 2);
    assert_eq!(mounts[0].service, RemoteServiceType::Smb);
    assert_eq!(mounts[0].mount_point, "/Volumes/share");
    assert_eq!(mounts[1].service, RemoteServiceType::WebDav);
    assert!(mounts[1].mount_point.ends_with("/mounts/dav"));
}

#[test]
fn parses_bonjour_browse_and_resolve() {
    let browse = "\
Browsing for _smb._tcp.local.\n\
12:00:00.100  Add        2  4 local.               _smb._tcp.           Studio NAS\n\
12:00:00.200  Add.       2  4 local.               _smb._tcp.           Printer Share\n\
12:00:01.000  Remove     2  4 local.               _smb._tcp.           Old Box\n";
    let names = parse_browse(browse, RemoteServiceType::Smb);
    assert_eq!(names, vec!["Studio NAS", "Printer Share"]);

    let resolve = "12:00:00.300  Studio\\032NAS._smb._tcp.local. can be reached at nas.local.:445 (interface 4)\n";
    let (host, port) = parse_resolve(resolve).unwrap();
    assert_eq!(host, "nas.local");
    assert_eq!(port, Some(445));
}

#[test]
fn sftp_requires_trusted_fingerprint() {
    let manager = manager();
    let request = SftpConnectionRequest {
        host: "127.0.0.1".into(),
        port: 1,
        username: "user".into(),
        password: Some("pw".into()),
        private_key_path: None,
        key_passphrase: None,
        host_key_fingerprint: Some("SHA256:unknown".into()),
    };
    // 端口 1 无服务，应当返回连接错误而不是崩溃。
    let err = manager.sftp_list(&request, "/").unwrap_err();
    assert_eq!(err.code, ErrorCode::Io);
}

#[test]
fn network_locations_round_trip() {
    let manager = manager();
    assert!(manager.list_locations().unwrap().is_empty());
    let saved = manager
        .save_location(NetworkLocation {
            id: "l1".into(),
            name: "NAS".into(),
            input: "smb://nas.local/share".into(),
        })
        .unwrap();
    assert_eq!(saved.len(), 1);
    let updated = manager
        .save_location(NetworkLocation {
            id: "l1".into(),
            name: "NAS 2".into(),
            input: "smb://nas.local/share".into(),
        })
        .unwrap();
    assert_eq!(updated.len(), 1);
    assert_eq!(updated[0].name, "NAS 2");
    let bad = manager.save_location(NetworkLocation {
        id: "l2".into(),
        name: "bad".into(),
        input: "ftp://x/y".into(),
    });
    assert_eq!(bad.unwrap_err().code, ErrorCode::Unsupported);
    assert!(manager.delete_location("l1").unwrap().is_empty());
}
