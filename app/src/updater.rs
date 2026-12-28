//! 关于页的更新检查、下载与重启安装。
//!
//! 不引入 HTTP 客户端依赖：检查与下载都调用系统的 `/usr/bin/curl`，
//! 响应解析与版本比较在 `logic::update`。测试可用环境变量把
//! `FINDER_RUST_UPDATE_URL` 指向 `file://` 的本地 JSON，不触碰网络。

use std::io::Read;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use contracts::{AppError, ErrorCode};

use crate::logic::update::{estimate_eta, DownloadProgress, ReleaseInfo};

/// 默认的更新源：GitHub 仓库最新 release 的 API。
pub const DEFAULT_UPDATE_URL: &str =
    "https://api.github.com/repos/LevantLaw/Finder-Rust/releases/latest";

fn update_url() -> String {
    std::env::var("FINDER_RUST_UPDATE_URL").unwrap_or_else(|_| DEFAULT_UPDATE_URL.to_owned())
}

fn curl_error(stderr: &[u8], status: std::process::ExitStatus) -> AppError {
    let text = String::from_utf8_lossy(stderr);
    let message = text.trim();
    let detail = if message.is_empty() {
        format!("curl exited with {status}")
    } else {
        message.to_owned()
    };
    AppError::new(ErrorCode::Io, detail)
}

/// 拉取最新版本信息。
pub fn fetch_latest() -> Result<ReleaseInfo, AppError> {
    let output = Command::new("/usr/bin/curl")
        .args([
            "-fsSL",
            "--connect-timeout",
            "3",
            "--max-time",
            "8",
            "-H",
            &format!("User-Agent: Finder-Rust/{}", env!("CARGO_PKG_VERSION")),
            "-H",
            "Accept: application/vnd.github+json",
            &update_url(),
        ])
        .stdin(Stdio::null())
        .output()
        .map_err(|error| AppError::new(ErrorCode::Io, error.to_string()))?;
    if !output.status.success() {
        return Err(curl_error(&output.stderr, output.status));
    }
    let body = String::from_utf8_lossy(&output.stdout);
    ReleaseInfo::parse(&body)
        .ok_or_else(|| AppError::new(ErrorCode::Internal, "unexpected update response"))
}

/// 用 HEAD 请求探测安装包总大小；取不到时返回 `None`。
fn content_length(url: &str) -> Option<u64> {
    let output = Command::new("/usr/bin/curl")
        .args(["-fsSIL", "--connect-timeout", "5", "--max-time", "15"])
        .arg(url)
        .stdin(Stdio::null())
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    text.lines()
        .filter_map(|line| {
            let (name, value) = line.split_once(':')?;
            if name.trim().eq_ignore_ascii_case("content-length") {
                value.trim().parse::<u64>().ok()
            } else {
                None
            }
        })
        .next_back()
}

/// 把安装包下载到临时目录，返回保存路径；下载过程中通过 `on_progress` 回报进度。
pub fn download(
    url: &str,
    version: &str,
    on_progress: &(dyn Fn(DownloadProgress) + Send + Sync),
) -> Result<String, AppError> {
    let dir = std::env::temp_dir().join("finder-rust-update");
    std::fs::create_dir_all(&dir)
        .map_err(|error| AppError::new(ErrorCode::Io, error.to_string()))?;
    let safe_version: String = version
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let path = dir.join(format!("Finder-Rust_{safe_version}.dmg"));
    let total = content_length(url);
    let mut child = Command::new("/usr/bin/curl")
        .args(["-fsSL", "--connect-timeout", "5", "--max-time", "600", "-o"])
        .arg(&path)
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| AppError::new(ErrorCode::Io, error.to_string()))?;
    let started = Instant::now();
    let mut reported = 0u64;
    let status = loop {
        if let Some(status) = child
            .try_wait()
            .map_err(|error| AppError::new(ErrorCode::Io, error.to_string()))?
        {
            break status;
        }
        let downloaded = std::fs::metadata(&path).map(|meta| meta.len()).unwrap_or(0);
        if downloaded != reported {
            reported = downloaded;
            let elapsed = started.elapsed().as_secs_f64();
            let speed = if elapsed > 0.2 {
                downloaded as f64 / elapsed
            } else {
                0.0
            };
            on_progress(DownloadProgress {
                downloaded,
                total,
                eta_secs: estimate_eta(downloaded, total, speed),
            });
        }
        std::thread::sleep(Duration::from_millis(200));
    };
    let mut stderr = Vec::new();
    if let Some(mut pipe) = child.stderr.take() {
        let _ = pipe.read_to_end(&mut stderr);
    }
    if !status.success() {
        return Err(curl_error(&stderr, status));
    }
    Ok(path.to_string_lossy().into_owned())
}

/// 更新替换脚本：先拷贝到同目录临时位置并校验签名，再原子替换原应用，
/// 任何一步失败都保留旧包并提示错误；结束时清理挂载点、临时目录和下载文件。
const INSTALL_SCRIPT: &str = r#"
set -eu
dmg="$1"
dest="$2"
parent="$(/usr/bin/dirname "$dest")"
base="$(/usr/bin/basename "$dest")"
mp=""
stage=""
backup=""
replaced=0

cleanup() {
  status=$?
  if [ -n "$mp" ] && [ -d "$mp" ]; then
    /usr/bin/hdiutil detach "$mp" >/dev/null 2>&1 || true
    /bin/rmdir "$mp" 2>/dev/null || true
  fi
  if [ -n "$stage" ] && [ -d "$stage" ]; then
    /bin/rm -rf "$stage" 2>/dev/null || true
  fi
  if [ -n "$dmg" ] && [ -f "$dmg" ]; then
    /bin/rm -f "$dmg" 2>/dev/null || true
    /bin/rmdir "$(/usr/bin/dirname "$dmg")" 2>/dev/null || true
  fi
  if [ "$status" -ne 0 ] && [ "$replaced" -eq 0 ]; then
    if [ -n "$backup" ] && [ -d "$backup" ] && [ ! -e "$dest" ]; then
      /bin/mv "$backup" "$dest" 2>/dev/null || true
    fi
    if [ -z "${FINDER_RUST_UPDATE_NO_ALERT:-}" ]; then
      /usr/bin/osascript -e 'display alert "Finder-Rust 更新失败" message "安装新版本时出错，已保留当前应用。" as critical' >/dev/null 2>&1 || true
    fi
    if [ -d "$dest" ] && [ -z "${FINDER_RUST_UPDATE_NO_OPEN:-}" ]; then
      /usr/bin/open "$dest" >/dev/null 2>&1 || true
    fi
  fi
  exit "$status"
}
trap cleanup EXIT

if [ -z "${FINDER_RUST_UPDATE_SKIP_SLEEP:-}" ]; then
  /bin/sleep 1
fi

[ -f "$dmg" ] || { echo "update dmg missing: $dmg" >&2; exit 1; }
[ -d "$dest" ] || { echo "destination bundle missing: $dest" >&2; exit 1; }

mp="$(/usr/bin/mktemp -d)"
/usr/bin/hdiutil attach -nobrowse -readonly -mountpoint "$mp" "$dmg" >/dev/null

src="$mp/Finder-Rust.app"
[ -d "$src" ] || { echo "Finder-Rust.app not found in disk image" >&2; exit 1; }

stage="$(/usr/bin/mktemp -d "$parent/.${base}.stage.XXXXXX")"
/usr/bin/ditto "$src" "$stage/$base"

if [ -z "${FINDER_RUST_UPDATE_SKIP_CODESIGN:-}" ]; then
  /usr/bin/codesign --verify --deep --strict "$stage/$base"
fi

backup="$parent/.${base}.backup.$$"
/bin/rm -rf "$backup"
/bin/mv "$dest" "$backup"
if ! /bin/mv "$stage/$base" "$dest"; then
  /bin/mv "$backup" "$dest"
  exit 1
fi
replaced=1
/bin/rm -rf "$backup"

/usr/bin/hdiutil detach "$mp" >/dev/null 2>&1 || true
/bin/rmdir "$mp" 2>/dev/null || true
mp=""

if [ -z "${FINDER_RUST_UPDATE_NO_OPEN:-}" ]; then
  /usr/bin/open "$dest"
fi
"#;

/// 用下载好的安装包替换当前 `.app` 并重新打开；`FINDER_RUST_NO_OPEN` 置位时只返回成功，
/// 供测试使用。
///
/// 替换由游离的 shell 脚本在应用退出后进行：挂载 dmg → 拷到临时目录 → 校验签名 →
/// 原子替换原 bundle（失败保留旧包）→ 卸载并清理下载文件 → 重新打开。
pub fn install_and_relaunch(download: &str) -> Result<(), AppError> {
    if std::env::var_os("FINDER_RUST_NO_OPEN").is_some() {
        return Ok(());
    }
    if !std::path::Path::new(download).is_file() {
        return Err(AppError::new(
            ErrorCode::NotFound,
            "update package file does not exist",
        ));
    }
    let exe =
        std::env::current_exe().map_err(|error| AppError::new(ErrorCode::Io, error.to_string()))?;
    let bundle = exe
        .ancestors()
        .find(|path| path.extension().is_some_and(|ext| ext == "app"))
        .map(std::path::PathBuf::from);
    let Some(bundle) = bundle else {
        // 开发环境直接运行二进制：没有可替换的 bundle，打开下载文件让用户自行安装。
        Command::new("/usr/bin/open")
            .arg(download)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|error| AppError::new(ErrorCode::Io, error.to_string()))?;
        return Ok(());
    };
    if !download.ends_with(".dmg") {
        return Err(AppError::new(
            ErrorCode::Unsupported,
            "update package is not a disk image",
        ));
    }
    Command::new("/bin/sh")
        .arg("-c")
        .arg(INSTALL_SCRIPT)
        .arg("finder-rust-update")
        .arg(download)
        .arg(&bundle)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| AppError::new(ErrorCode::Io, error.to_string()))?;
    Ok(())
}

/// 当前进程是否运行在打包后的 `.app` bundle 内。
pub fn running_in_bundle() -> bool {
    std::env::current_exe().is_ok_and(|exe| {
        exe.ancestors()
            .any(|path| path.extension().is_some_and(|ext| ext == "app"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fetch_latest_reads_release_from_file_url() {
        let dir = std::env::temp_dir().join(format!("finder-update-unit-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("latest.json");
        std::fs::write(
            &file,
            r#"{"tag_name":"v9.9.9","html_url":"https://example.com","assets":[]}"#,
        )
        .unwrap();
        let url = format!("file://{}", file.display());
        // 环境变量在进程内共享；用唯一变量值并在结束时恢复。
        let key = "FINDER_RUST_UPDATE_URL";
        let previous = std::env::var_os(key);
        std::env::set_var(key, &url);
        let release = fetch_latest().expect("reads json");
        match previous {
            Some(value) => std::env::set_var(key, value),
            None => std::env::remove_var(key),
        }
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(release.version, "9.9.9");
    }

    #[test]
    fn install_script_preserves_bundle_and_cleans_dmg_on_failure() {
        let root =
            std::env::temp_dir().join(format!("finder-update-script-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let download_dir = root.join("finder-rust-update");
        std::fs::create_dir_all(&download_dir).unwrap();
        let dmg = download_dir.join("Finder-Rust_9.9.9.dmg");
        std::fs::write(&dmg, b"not a valid disk image").unwrap();

        let bundle = root.join("Finder-Rust.app");
        std::fs::create_dir_all(&bundle).unwrap();
        let marker = bundle.join("Contents").join("marker.txt");
        std::fs::create_dir_all(marker.parent().unwrap()).unwrap();
        std::fs::write(&marker, b"keep-old-app").unwrap();

        let status = Command::new("/bin/sh")
            .arg("-c")
            .arg(INSTALL_SCRIPT)
            .arg("finder-rust-update")
            .arg(&dmg)
            .arg(&bundle)
            .env("FINDER_RUST_UPDATE_SKIP_SLEEP", "1")
            .env("FINDER_RUST_UPDATE_NO_ALERT", "1")
            .env("FINDER_RUST_UPDATE_NO_OPEN", "1")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .expect("runs install script");

        assert!(!status.success(), "corrupt dmg must fail");
        assert!(bundle.is_dir(), "existing app bundle must be preserved");
        assert_eq!(std::fs::read(&marker).unwrap(), b"keep-old-app");
        assert!(!dmg.exists(), "downloaded dmg must be cleaned up on exit");

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn install_script_has_safety_guards() {
        assert!(INSTALL_SCRIPT.contains("set -eu"));
        assert!(INSTALL_SCRIPT.contains("codesign --verify --deep --strict"));
        assert!(INSTALL_SCRIPT.contains("trap cleanup EXIT"));
    }
}
