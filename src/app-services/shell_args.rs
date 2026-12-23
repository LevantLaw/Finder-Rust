//! 系统打开与外部命令的参数拼装、校验。

use std::path::Path;
use std::process::Stdio;

use contracts::{AppError, ErrorCode};

pub fn validate_web_url(url: &str) -> Result<(), AppError> {
    let value = url.trim();
    if value.starts_with("https://") || value.starts_with("http://") {
        Ok(())
    } else {
        Err(AppError::new(
            ErrorCode::InvalidPath,
            "只允许打开 http/https 链接",
        ))
    }
}

pub fn validate_absolute_paths(paths: &[String]) -> Result<(), AppError> {
    if paths.is_empty() {
        return Err(AppError::new(ErrorCode::InvalidPath, "没有可操作的文件"));
    }
    for path in paths {
        if !path.starts_with('/') {
            return Err(AppError::new(
                ErrorCode::InvalidPath,
                format!("需要绝对路径: {path}"),
            ));
        }
    }
    Ok(())
}

pub fn validate_bundle_id(bundle_id: &str) -> Result<String, AppError> {
    let id = bundle_id.trim();
    if id.is_empty()
        || id.starts_with('-')
        || !id
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '_'))
    {
        return Err(AppError::new(ErrorCode::InvalidPath, "无效的应用标识"));
    }
    Ok(id.to_owned())
}

pub fn open_entries_args(paths: &[String]) -> Vec<String> {
    paths.to_vec()
}

pub fn is_finder_bundle(bundle_id: &str) -> bool {
    bundle_id.eq_ignore_ascii_case("com.apple.finder")
}

pub fn is_terminal_bundle(bundle_id: &str) -> bool {
    bundle_id.eq_ignore_ascii_case("com.apple.Terminal")
}

pub fn open_with_app_args(paths: &[String], bundle_id: &str) -> Vec<String> {
    if is_finder_bundle(bundle_id) {
        return reveal_in_finder_args(paths);
    }
    if is_terminal_bundle(bundle_id) {
        if let Some(first) = paths.first() {
            return open_in_terminal_args(&containing_directory(first));
        }
    }
    let mut args = vec!["-b".to_string(), bundle_id.to_string()];
    args.extend(paths.iter().cloned());
    args
}

/// 显式激活访达并打开条目所在目录：`open -R` 会被 `NSFileViewer` 接管，`-b` 不会。
pub fn reveal_in_finder_args(paths: &[String]) -> Vec<String> {
    let mut dirs: Vec<String> = Vec::new();
    for path in paths {
        let directory = containing_directory(path);
        if !dirs.contains(&directory) {
            dirs.push(directory);
        }
    }
    let mut args = vec!["-b".to_string(), "com.apple.finder".to_string()];
    args.extend(dirs);
    args
}

pub fn containing_directory(path: &str) -> String {
    let target = Path::new(path);
    if target.is_dir() {
        return path.to_owned();
    }
    target
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .map(|parent| parent.to_string_lossy().into_owned())
        .unwrap_or_else(|| "/".to_string())
}

pub fn open_in_terminal_args(directory: &str) -> Vec<String> {
    vec![
        "-a".to_string(),
        "Terminal".to_string(),
        directory.to_string(),
    ]
}

pub fn spawn_open(args: &[String]) -> Result<(), AppError> {
    std::process::Command::new("/usr/bin/open")
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|err| AppError::new(ErrorCode::Internal, err.to_string()))
}

/// 新窗口标签：取 `window-N` 中最大的编号加一。
pub fn next_window_label(existing: &[String]) -> String {
    let max = existing
        .iter()
        .filter_map(|label| label.strip_prefix("window-")?.parse::<u32>().ok())
        .max()
        .unwrap_or(0);
    format!("window-{}", max + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_url_rejects_non_web_schemes() {
        assert!(validate_web_url("https://github.com/LevantLaw/Finder-Rust").is_ok());
        assert!(validate_web_url("file:///etc/passwd").is_err());
        assert!(validate_web_url("javascript:alert(1)").is_err());
    }

    #[test]
    fn next_window_label_uses_first_free_sequence() {
        assert_eq!(next_window_label(&[]), "window-1");
        assert_eq!(next_window_label(&["main".to_string()]), "window-1");
        assert_eq!(
            next_window_label(&["main".to_string(), "window-1".to_string()]),
            "window-2"
        );
        assert_eq!(next_window_label(&["window-3".to_string()]), "window-4");
    }

    #[test]
    fn open_command_arguments_are_built_without_shell_quoting() {
        let paths = vec!["/tmp/a b.txt".to_string(), "/tmp/c.txt".to_string()];
        assert_eq!(open_entries_args(&paths), paths);
        assert_eq!(
            open_with_app_args(&paths, "com.example.demo"),
            vec![
                "-b".to_string(),
                "com.example.demo".to_string(),
                "/tmp/a b.txt".to_string(),
                "/tmp/c.txt".to_string(),
            ]
        );
    }

    #[test]
    fn open_in_terminal_uses_parent_for_files() {
        let dir = std::env::temp_dir().join(format!("finder-rust-term-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("demo.txt");
        std::fs::write(&file, b"x").unwrap();
        assert_eq!(
            containing_directory(&file.to_string_lossy()),
            dir.to_string_lossy()
        );
        assert_eq!(
            containing_directory(&dir.to_string_lossy()),
            dir.to_string_lossy()
        );
        assert_eq!(
            open_in_terminal_args("/tmp/dir"),
            vec![
                "-a".to_string(),
                "Terminal".to_string(),
                "/tmp/dir".to_string()
            ]
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn finder_opens_containing_directories_without_duplicates() {
        let dir = std::env::temp_dir().join(format!("finder-rust-reveal-{}", std::process::id()));
        let sub = dir.join("sub");
        std::fs::create_dir_all(&sub).unwrap();
        let file = dir.join("demo.txt");
        std::fs::write(&file, b"x").unwrap();
        let file_path = file.to_string_lossy().into_owned();
        let dir_path = dir.to_string_lossy().into_owned();
        let sub_path = sub.to_string_lossy().into_owned();
        assert_eq!(
            reveal_in_finder_args(&[file_path.clone(), dir_path.clone(), sub_path.clone()]),
            vec![
                "-b".to_string(),
                "com.apple.finder".to_string(),
                dir_path.clone(),
                sub_path.clone(),
            ]
        );
        assert_eq!(
            open_with_app_args(std::slice::from_ref(&file_path), "com.apple.finder"),
            vec![
                "-b".to_string(),
                "com.apple.finder".to_string(),
                dir_path.clone(),
            ]
        );
        assert_eq!(
            open_with_app_args(&[file_path], "com.apple.Terminal"),
            vec!["-a".to_string(), "Terminal".to_string(), dir_path,]
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn validates_bundle_ids_and_paths() {
        assert!(validate_bundle_id("com.microsoft.VSCode").is_ok());
        assert!(validate_bundle_id("").is_err());
        assert!(validate_bundle_id("-b").is_err());
        assert!(validate_bundle_id("com.example;rm").is_err());
        assert!(validate_absolute_paths(&["/tmp/a".to_string()]).is_ok());
        assert!(validate_absolute_paths(&["relative".to_string()]).is_err());
        assert!(validate_absolute_paths(&[]).is_err());
    }
}
