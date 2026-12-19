//! 系统废纸篓：经访达枚举与清空。
//!
//! macOS 的 `~/.Trash` 受 TCC 保护，直接读目录会失败；通过 AppleScript 让访达
//! 返回废纸篓内每个条目的 POSIX 路径。

use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use contracts::{AppError, ErrorCode};

/// 侧栏与前端共用的废纸篓哨兵路径。
pub const SYSTEM_TRASH_PATH: &str = "__system_trash__";

pub fn is_trash_path(path: &str) -> bool {
    path == SYSTEM_TRASH_PATH
}

const LIST_TRASH_SCRIPT: &str = r#"tell application "Finder"
set output to ""
repeat with anItem in (get every item of trash)
try
set itemPath to POSIX path of (anItem as alias)
set output to output & itemPath & linefeed
end try
end repeat
return output
end tell"#;

const EMPTY_TRASH_SCRIPT: &str = r#"tell application "Finder" to empty trash"#;

/// 把访达输出按行拆成绝对 POSIX 路径；空行、相对路径与重复项都跳过。
pub fn parse_trash_paths(output: &str) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    for line in output.lines() {
        let clean = line.trim().trim_end_matches('/');
        if clean.is_empty() || !clean.starts_with('/') {
            continue;
        }
        let path = PathBuf::from(clean);
        if !paths.contains(&path) {
            paths.push(path);
        }
    }
    paths
}

pub fn list_trash_paths() -> Result<Vec<PathBuf>, AppError> {
    let output = run_finder_script(LIST_TRASH_SCRIPT, Duration::from_secs(15))?;
    Ok(parse_trash_paths(&output))
}

pub fn empty_trash() -> Result<(), AppError> {
    run_finder_script(EMPTY_TRASH_SCRIPT, Duration::from_secs(30)).map(|_| ())
}

fn run_finder_script(script: &str, timeout: Duration) -> Result<String, AppError> {
    let mut child = Command::new("/usr/bin/osascript")
        .args(["-e", script])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|err| AppError::new(ErrorCode::Internal, err.to_string()))?;
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    // 输出可能很长（废纸篓里条目多），必须并行读走管道，否则子进程会卡在写满的缓冲区上。
    let stdout_reader = std::thread::spawn(move || {
        let mut buf = String::new();
        if let Some(mut out) = stdout {
            let _ = out.read_to_string(&mut buf);
        }
        buf
    });
    let stderr_reader = std::thread::spawn(move || {
        let mut buf = String::new();
        if let Some(mut err) = stderr {
            let _ = err.read_to_string(&mut buf);
        }
        buf
    });
    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = stdout_reader.join();
                    let _ = stderr_reader.join();
                    return Err(AppError::new(ErrorCode::Internal, "访达操作超时"));
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(err) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = stdout_reader.join();
                let _ = stderr_reader.join();
                return Err(AppError::new(ErrorCode::Internal, err.to_string()));
            }
        }
    };
    let stdout = stdout_reader.join().unwrap_or_default();
    let stderr = stderr_reader.join().unwrap_or_default();
    if status.success() {
        return Ok(stdout);
    }
    let message = stderr.trim();
    let lower = message.to_ascii_lowercase();
    let code = if lower.contains("-1743")
        || lower.contains("not authorized")
        || lower.contains("not allowed")
        || lower.contains("assistive")
    {
        ErrorCode::PermissionDenied
    } else {
        ErrorCode::Internal
    };
    let text = if message.is_empty() {
        "访达操作失败".to_string()
    } else {
        message.to_string()
    };
    Err(AppError::new(code, text))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_absolute_paths_and_skips_noise() {
        let raw = "/Users/me/.Trash/a.txt\n\n  /Users/me/.Trash/folder/  \nrelative\n/Users/me/.Trash/a.txt\n";
        assert_eq!(
            parse_trash_paths(raw),
            vec![
                PathBuf::from("/Users/me/.Trash/a.txt"),
                PathBuf::from("/Users/me/.Trash/folder")
            ]
        );
    }

    #[test]
    fn sentinel_is_recognized() {
        assert!(is_trash_path(SYSTEM_TRASH_PATH));
        assert!(!is_trash_path("/Users/me/.Trash"));
    }
}
