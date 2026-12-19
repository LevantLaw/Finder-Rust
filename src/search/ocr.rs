//! 图片文字识别钩子。macOS 上通过 Swift Vision 辅助脚本识别（脚本在 `bridges/macos/Media/ocr.swift`），
//! 路径由环境变量 `FINDER_RUST_OCR_HELPER` 指定；未配置时识别结果为空，索引仍可用。

use std::path::Path;
use std::process::Command;

pub trait OcrEngine: Send + Sync {
    fn recognize(&self, path: &Path) -> String;
}

pub struct VisionOcr {
    helper: std::path::PathBuf,
}

impl VisionOcr {
    /// 从环境变量读取辅助脚本路径；未配置或文件不存在时返回 None。
    pub fn from_env() -> Option<Self> {
        let helper = std::env::var_os("FINDER_RUST_OCR_HELPER")?;
        let helper = std::path::PathBuf::from(helper);
        helper.is_file().then_some(Self { helper })
    }

    pub fn new(helper: impl Into<std::path::PathBuf>) -> Self {
        Self {
            helper: helper.into(),
        }
    }
}

impl OcrEngine for VisionOcr {
    fn recognize(&self, path: &Path) -> String {
        let extension = self
            .helper
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("");
        let mut command = if extension == "swift" {
            let mut cmd = Command::new("/usr/bin/swift");
            cmd.arg(&self.helper);
            cmd
        } else {
            Command::new(&self.helper)
        };
        let output = command.arg(path).output();
        match output {
            Ok(out) if out.status.success() => {
                String::from_utf8_lossy(&out.stdout).trim().to_owned()
            }
            _ => String::new(),
        }
    }
}
