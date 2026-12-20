//! Home 脚本命令：把多条命令包装成临时 .command 文件，在默认终端中运行。

use contracts::{AppError, ErrorCode};
use std::path::{Path, PathBuf};

const MAX_NAME: usize = 80;
const MAX_COMMAND: usize = 16384;

fn validate(name: &str, command: &str, shell: &str) -> Result<(), AppError> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.chars().count() > MAX_NAME {
        return Err(AppError::new(
            ErrorCode::InvalidPath,
            "命令名称不能为空，且不能超过 80 个字符。",
        ));
    }
    if command.trim().is_empty() || command.chars().count() > MAX_COMMAND || command.contains('\0')
    {
        return Err(AppError::new(
            ErrorCode::InvalidPath,
            "请输入有效的命令（最多 16384 个字符）。",
        ));
    }
    if !matches!(shell, "/bin/zsh" | "/bin/bash" | "/bin/sh") {
        return Err(AppError::new(
            ErrorCode::InvalidPath,
            "请选择 zsh、bash 或 sh。",
        ));
    }
    Ok(())
}

/// 单引号包裹，内部单引号写成 `'"'"'`。
pub fn quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\"'\"'"))
}

pub fn expand_home(path: &str, home: &Path) -> String {
    if path == "~" {
        return home.to_string_lossy().into_owned();
    }
    if let Some(rest) = path.strip_prefix("~/") {
        return home.join(rest).to_string_lossy().into_owned();
    }
    path.to_string()
}

/// 生成临时启动脚本内容；`$SCRIPT` 与 `$SCRIPT_DIR` 可供命令引用。
pub fn build_terminal_script(script: &str, command: &str, shell: &str, directory: &str) -> String {
    let parent = Path::new(script)
        .parent()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|| "/".into());
    format!(
        "#!/bin/sh\n/bin/rm -f -- \"$0\"\nexport SCRIPT={}\nexport SCRIPT_DIR={}\nexport PATH=\"/opt/homebrew/bin:/usr/local/bin:$PATH\"\ncd {} || exit 1\nexec {} -c {}\n",
        quote(script),
        quote(&parent),
        quote(directory),
        quote(shell),
        quote(command)
    )
}

pub fn run(
    path: &str,
    name: &str,
    command: &str,
    shell: &str,
    working_directory: &str,
) -> Result<(), AppError> {
    validate(name, command, shell)?;
    let script = PathBuf::from(path.trim());
    if !script.is_absolute() {
        return Err(AppError::new(
            ErrorCode::InvalidPath,
            "脚本路径必须是绝对路径",
        ));
    }
    if !script.is_file() {
        return Err(AppError::new(ErrorCode::NotFound, "脚本不存在或已被移动。"));
    }
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/"));
    let script_text = script.to_string_lossy().into_owned();
    let directory = {
        let raw = working_directory.trim();
        let expanded = if raw.is_empty() {
            Path::new(&script_text)
                .parent()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_else(|| "/".into())
        } else {
            expand_home(raw, &home)
        };
        if !Path::new(&expanded).is_dir() {
            return Err(AppError::new(
                ErrorCode::InvalidPath,
                format!("工作目录不存在：{expanded}"),
            ));
        }
        expanded
    };
    if !Path::new(shell).is_file() {
        return Err(AppError::new(ErrorCode::NotFound, "所选 Shell 不存在。"));
    }
    let content = build_terminal_script(&script_text, command, shell, &directory);
    let dir = std::env::temp_dir().join("FinderRustScripts");
    std::fs::create_dir_all(&dir)
        .map_err(|e| AppError::new(ErrorCode::Io, format!("无法创建临时目录: {e}")))?;
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let launch = dir.join(format!(
        "Finder-Rust-{nanos}-{}.command",
        std::process::id()
    ));
    std::fs::write(&launch, content)
        .map_err(|e| AppError::new(ErrorCode::Io, format!("无法写入启动脚本: {e}")))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&launch, std::fs::Permissions::from_mode(0o700));
    }
    let status = std::process::Command::new("/usr/bin/open")
        .arg(&launch)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
    match status {
        Ok(s) if s.success() => Ok(()),
        _ => {
            let _ = std::fs::remove_file(&launch);
            Err(AppError::new(
                ErrorCode::Internal,
                "无法在默认终端中执行命令。",
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn script_quotes_paths_and_uses_parent_directory() {
        let content = build_terminal_script(
            "/Users/me/My Script's/run.sh",
            "echo \"$SCRIPT\"",
            "/bin/zsh",
            "/Users/me/My Script's",
        );
        assert!(content.contains("export SCRIPT='/Users/me/My Script'\"'\"'s/run.sh'"));
        assert!(content.contains("export SCRIPT_DIR='/Users/me/My Script'\"'\"'s'"));
        assert!(content.contains("cd '/Users/me/My Script'\"'\"'s' || exit 1"));
        assert!(content.contains("exec '/bin/zsh' -c 'echo \"$SCRIPT\"'"));
        assert!(content.starts_with("#!/bin/sh\n/bin/rm -f -- \"$0\"\n"));
    }

    #[test]
    fn validation_rejects_bad_shell_and_empty_fields() {
        assert!(validate("", "ls", "/bin/zsh").is_err());
        assert!(validate("run", "", "/bin/zsh").is_err());
        assert!(validate("run", "ls", "/bin/fish").is_err());
        assert!(validate("run", "ls", "/bin/zsh").is_ok());
        assert_eq!(
            expand_home("~/bin", Path::new("/Users/me")),
            "/Users/me/bin"
        );
    }
}
