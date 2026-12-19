use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use contracts::{ErrorCode, PlatformBridge};
use system::SystemManager;

fn script(tag: &str, body: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("finder_rust_system_bridge_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("{tag}.sh"));
    std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

#[test]
fn quicklook_and_promise_call_bridge_helper() {
    let capture = std::env::temp_dir().join(format!(
        "finder_rust_system_bridge_{}_args.txt",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&capture);
    let helper = script(
        "ok",
        &format!("printf '%s\\n' \"$@\" > '{}'; exit 0", capture.display()),
    );
    let manager = SystemManager::with_bridge_helper(helper);
    let status = manager.bridge_status();
    assert!(status.quicklook && status.file_promise);

    manager.quicklook("/tmp/sample.pdf").unwrap();
    let captured = std::fs::read_to_string(&capture).unwrap();
    assert_eq!(
        captured.lines().collect::<Vec<_>>(),
        vec!["quicklook", "/tmp/sample.pdf"]
    );

    manager
        .copy_file_promises(vec!["/tmp/a.txt".into(), "/tmp/b.txt".into()])
        .unwrap();
    let captured = std::fs::read_to_string(&capture).unwrap();
    assert_eq!(
        captured.lines().collect::<Vec<_>>(),
        vec!["promise", "/tmp/a.txt", "/tmp/b.txt"]
    );

    assert_eq!(
        manager.quicklook("relative/path").unwrap_err().code,
        ErrorCode::InvalidPath
    );
    assert_eq!(
        manager.copy_file_promises(Vec::new()).unwrap_err().code,
        ErrorCode::InvalidPath
    );
}

#[test]
fn helper_failure_maps_to_cancelled() {
    let failing = script(
        "fail",
        "echo '{\"result\":\"failed\",\"message\":\"已取消\"}'; exit 2",
    );
    let manager = SystemManager::with_bridge_helper(failing);
    let err = manager.quicklook("/tmp/sample.pdf").unwrap_err();
    assert_eq!(err.code, ErrorCode::Cancelled);
    assert_eq!(err.message, "已取消");
}
