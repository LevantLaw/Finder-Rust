//! 文件转换服务：图片（PNG/JPEG，含 SVG/WebP/ICO/ICNS 等来源）与文档（PDF/DOCX/RTF/HTML/TXT/ODT）。
//! 判断可用格式，底层使用 macOS 自带的 sips/qlmanage/textutil/cupsfilter。

use std::path::{Path, PathBuf};
use std::process::Command;

use contracts::{AppError, ConvertDocumentRequest, ConvertImageRequest, ConvertService, ErrorCode};

pub const TEXT_EXTENSIONS: &[&str] = &[
    "txt",
    "text",
    "md",
    "markdown",
    "log",
    "csv",
    "tsv",
    "json",
    "jsonl",
    "xml",
    "yaml",
    "yml",
    "ini",
    "conf",
    "config",
    "toml",
    "properties",
    "env",
    "editorconfig",
    "gitignore",
    "gitattributes",
    "dockerignore",
    "npmignore",
    "nfo",
    "readme",
    "rst",
    "tex",
    "adoc",
    "asciidoc",
    "org",
    "srt",
    "vtt",
    "ass",
    "ssa",
    "lrc",
    "cue",
    "sh",
    "zsh",
    "bash",
    "fish",
    "ps1",
    "cs",
    "fs",
    "vb",
    "js",
    "jsx",
    "ts",
    "tsx",
    "html",
    "htm",
    "css",
    "scss",
    "less",
    "py",
    "rb",
    "php",
    "java",
    "kt",
    "kts",
    "swift",
    "m",
    "mm",
    "h",
    "hpp",
    "c",
    "cpp",
    "go",
    "rs",
    "sql",
    "graphql",
    "gql",
    "ipynb",
    "lua",
    "r",
    "rmd",
    "scala",
    "sc",
    "clj",
    "cljs",
    "groovy",
    "gradle",
    "dart",
    "ex",
    "exs",
    "erl",
    "hrl",
    "pl",
    "pm",
    "t",
    "vim",
    "asm",
    "s",
    "f",
    "f90",
    "pas",
    "d",
    "zig",
    "sol",
    "vue",
    "svelte",
    "astro",
    "make",
    "mk",
    "cmake",
    "dockerfile",
];

pub const TEXT_NAMES: &[&str] = &[
    "README",
    "README.md",
    "README.txt",
    "CHANGELOG",
    "CHANGES",
    "NEWS",
    "LICENSE",
    "COPYING",
    "NOTICE",
    "AUTHORS",
    "CONTRIBUTORS",
    "Makefile",
    "GNUmakefile",
    "Dockerfile",
    "Containerfile",
    "Gemfile",
    "Rakefile",
    "Podfile",
    "Brewfile",
    "Procfile",
    "Vagrantfile",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ConversionFormat {
    Docx,
    Pdf,
    Png,
    Jpg,
}

impl ConversionFormat {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Docx => "docx",
            Self::Pdf => "pdf",
            Self::Png => "png",
            Self::Jpg => "jpg",
        }
    }

    pub fn from_command(command_id: &str) -> Option<Self> {
        match command_id {
            "to-docx" => Some(Self::Docx),
            "to-pdf" => Some(Self::Pdf),
            "to-png" => Some(Self::Png),
            "to-jpg" => Some(Self::Jpg),
            _ => None,
        }
    }
}

fn extension_lower(path: &Path) -> String {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default()
}

pub fn is_text_file(path: &Path) -> bool {
    if TEXT_EXTENSIONS.contains(&extension_lower(path).as_str()) {
        return true;
    }
    path.file_name()
        .and_then(|name| name.to_str())
        .map(|name| {
            TEXT_NAMES
                .iter()
                .any(|item| item.eq_ignore_ascii_case(name))
        })
        .unwrap_or(false)
}

/// 返回路径可用的转换格式。
pub fn available_formats(path: &Path) -> Vec<ConversionFormat> {
    if !path.is_absolute() || path.is_dir() {
        return Vec::new();
    }
    match extension_lower(path).as_str() {
        "doc" | "docx" => vec![ConversionFormat::Pdf],
        "svg" | "ico" | "icns" | "webp" => vec![ConversionFormat::Png, ConversionFormat::Jpg],
        "md" | "markdown" => vec![ConversionFormat::Docx, ConversionFormat::Pdf],
        _ if is_text_file(path) => vec![ConversionFormat::Docx, ConversionFormat::Pdf],
        _ => Vec::new(),
    }
}

fn run(cmd: &mut Command) -> Result<String, AppError> {
    let out = cmd
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| AppError::new(ErrorCode::Io, format!("无法执行系统命令: {e}")))?;
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    if out.status.success() {
        Ok(stdout)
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

fn unique_temp_dir(tag: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    std::env::temp_dir().join(format!("finder-rust-{tag}-{}-{nanos}", std::process::id()))
}

#[derive(Debug, Clone, Default)]
pub struct FileConversionService;

impl FileConversionService {
    pub fn new() -> Self {
        Self
    }

    pub fn available_formats(&self, path: &str) -> Vec<String> {
        available_formats(Path::new(path))
            .into_iter()
            .map(|format| format.extension().to_string())
            .collect()
    }

    pub fn convert_to_format(
        &self,
        input: &Path,
        format: ConversionFormat,
        output: &Path,
        image_size: Option<(u32, u32)>,
    ) -> Result<(), AppError> {
        match format {
            ConversionFormat::Png | ConversionFormat::Jpg => {
                self.convert_image(ConvertImageRequest {
                    input: input.to_string_lossy().into_owned(),
                    output: output.to_string_lossy().into_owned(),
                    format: if format == ConversionFormat::Png {
                        "png".into()
                    } else {
                        "jpeg".into()
                    },
                    width: image_size.map(|(w, _)| w),
                    height: image_size.map(|(_, h)| h),
                })
            }
            ConversionFormat::Docx | ConversionFormat::Pdf => {
                self.convert_document(ConvertDocumentRequest {
                    input: input.to_string_lossy().into_owned(),
                    output: output.to_string_lossy().into_owned(),
                    format: format.extension().to_string(),
                })
            }
        }
    }
}

impl ConvertService for FileConversionService {
    fn convert_image(&self, request: ConvertImageRequest) -> Result<(), AppError> {
        let input = Path::new(&request.input);
        if !input.is_file() {
            return Err(AppError::new(ErrorCode::NotFound, "输入图片不存在"));
        }
        let format = match request.format.to_ascii_lowercase().as_str() {
            "png" => "png",
            "jpg" | "jpeg" => "jpeg",
            other => {
                return Err(AppError::new(
                    ErrorCode::Unsupported,
                    format!("不支持的图片格式: {other}"),
                ))
            }
        };
        let output = Path::new(&request.output);
        if let Some(parent) = output.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| AppError::new(ErrorCode::Io, format!("无法创建输出目录: {e}")))?;
        }
        let is_svg = extension_lower(input) == "svg";
        if is_svg {
            let tmp = unique_temp_dir("svg");
            let _ = std::fs::remove_dir_all(&tmp);
            std::fs::create_dir_all(&tmp)
                .map_err(|e| AppError::new(ErrorCode::Io, format!("无法创建临时目录: {e}")))?;
            let size = request
                .width
                .or(request.height)
                .unwrap_or(1024)
                .max(16)
                .to_string();
            let rendered = run(Command::new("/usr/bin/qlmanage")
                .args(["-t", "-s", &size, "-o"])
                .arg(&tmp)
                .arg(input));
            if let Err(err) = rendered {
                let _ = std::fs::remove_dir_all(&tmp);
                return Err(err);
            }
            let produced = std::fs::read_dir(&tmp)
                .ok()
                .and_then(|mut it| it.next())
                .and_then(|e| e.ok())
                .map(|e| e.path())
                .ok_or_else(|| AppError::new(ErrorCode::Io, "SVG 渲染没有生成文件"))?;
            let mut cmd = Command::new("/usr/bin/sips");
            cmd.args(["-s", "format", format]);
            if let Some(w) = request.width {
                cmd.args(["--resampleWidth", &w.to_string()]);
            } else if let Some(h) = request.height {
                cmd.args(["--resampleHeight", &h.to_string()]);
            }
            cmd.arg(&produced).arg("--out").arg(output);
            let result = run(&mut cmd);
            let _ = std::fs::remove_dir_all(&tmp);
            return result.map(|_| ());
        }
        let mut cmd = Command::new("/usr/bin/sips");
        cmd.args(["-s", "format", format]);
        if let Some(w) = request.width {
            cmd.args(["--resampleWidth", &w.to_string()]);
        } else if let Some(h) = request.height {
            cmd.args(["--resampleHeight", &h.to_string()]);
        }
        cmd.arg(input).arg("--out").arg(output);
        run(&mut cmd).map(|_| ())
    }

    fn convert_document(&self, request: ConvertDocumentRequest) -> Result<(), AppError> {
        let input = Path::new(&request.input);
        if !input.is_file() {
            return Err(AppError::new(ErrorCode::NotFound, "输入文档不存在"));
        }
        let output = Path::new(&request.output);
        if let Some(parent) = output.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| AppError::new(ErrorCode::Io, format!("无法创建输出目录: {e}")))?;
        }
        let format = request.format.to_ascii_lowercase();
        match format.as_str() {
            "pdf" => {
                let out = Command::new("/usr/sbin/cupsfilter")
                    .args(["-m", "application/pdf"])
                    .arg(input)
                    .stdin(std::process::Stdio::null())
                    .output()
                    .map_err(|e| {
                        AppError::new(ErrorCode::Io, format!("无法执行 cupsfilter: {e}"))
                    })?;
                if out.status.success() && !out.stdout.is_empty() {
                    return std::fs::write(output, out.stdout)
                        .map_err(|e| AppError::new(ErrorCode::Io, format!("写入输出失败: {e}")));
                }
                // Markdown / 部分文本格式先转 HTML 再交给 cupsfilter。
                let tmp = unique_temp_dir("pdf");
                let _ = std::fs::remove_dir_all(&tmp);
                std::fs::create_dir_all(&tmp)
                    .map_err(|e| AppError::new(ErrorCode::Io, format!("无法创建临时目录: {e}")))?;
                let source = if matches!(extension_lower(input).as_str(), "md" | "markdown") {
                    let txt = tmp.join("input.txt");
                    std::fs::copy(input, &txt).map_err(|e| {
                        AppError::new(ErrorCode::Io, format!("复制临时文件失败: {e}"))
                    })?;
                    txt
                } else {
                    input.to_path_buf()
                };
                let html = tmp.join("input.html");
                let converted = run(Command::new("/usr/bin/textutil")
                    .args(["-convert", "html", "-output"])
                    .arg(&html)
                    .arg(&source));
                let result = match converted {
                    Ok(_) => {
                        let fallback = Command::new("/usr/sbin/cupsfilter")
                            .args(["-m", "application/pdf"])
                            .arg(&html)
                            .stdin(std::process::Stdio::null())
                            .output();
                        match fallback {
                            Ok(out) if out.status.success() && !out.stdout.is_empty() => {
                                std::fs::write(output, out.stdout).map_err(|e| {
                                    AppError::new(ErrorCode::Io, format!("写入输出失败: {e}"))
                                })
                            }
                            Ok(out) => {
                                let stderr = String::from_utf8_lossy(&out.stderr);
                                Err(AppError::new(
                                    ErrorCode::Io,
                                    format!("转换为 PDF 失败: {}", stderr.trim()),
                                ))
                            }
                            Err(e) => Err(AppError::new(
                                ErrorCode::Io,
                                format!("无法执行 cupsfilter: {e}"),
                            )),
                        }
                    }
                    Err(err) => Err(err),
                };
                let _ = std::fs::remove_dir_all(&tmp);
                result
            }
            "docx" | "rtf" | "html" | "txt" | "odt" => {
                let tmp = unique_temp_dir("doc");
                let _ = std::fs::remove_dir_all(&tmp);
                let source = if matches!(extension_lower(input).as_str(), "md" | "markdown") {
                    std::fs::create_dir_all(&tmp).map_err(|e| {
                        AppError::new(ErrorCode::Io, format!("无法创建临时目录: {e}"))
                    })?;
                    let txt = tmp.join("input.txt");
                    std::fs::copy(input, &txt).map_err(|e| {
                        AppError::new(ErrorCode::Io, format!("复制临时文件失败: {e}"))
                    })?;
                    txt
                } else {
                    input.to_path_buf()
                };
                let mut cmd = Command::new("/usr/bin/textutil");
                cmd.args(["-convert", &format, "-output"])
                    .arg(output)
                    .arg(&source);
                let result = run(&mut cmd);
                let _ = std::fs::remove_dir_all(&tmp);
                result.map(|_| ())
            }
            other => Err(AppError::new(
                ErrorCode::Unsupported,
                format!("不支持的文档格式: {other}"),
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_match_original_plugin_rules() {
        assert_eq!(
            available_formats(Path::new("/tmp/a.docx")),
            vec![ConversionFormat::Pdf]
        );
        assert_eq!(
            available_formats(Path::new("/tmp/a.svg")),
            vec![ConversionFormat::Png, ConversionFormat::Jpg]
        );
        assert_eq!(
            available_formats(Path::new("/tmp/a.md")),
            vec![ConversionFormat::Docx, ConversionFormat::Pdf]
        );
        assert_eq!(
            available_formats(Path::new("/tmp/a.txt")),
            vec![ConversionFormat::Docx, ConversionFormat::Pdf]
        );
        assert!(available_formats(Path::new("/tmp/a.bin")).is_empty());
        assert!(is_text_file(Path::new("/tmp/Makefile")));
        assert_eq!(
            ConversionFormat::from_command("to-jpg"),
            Some(ConversionFormat::Jpg)
        );
        assert_eq!(ConversionFormat::from_command("unknown"), None);
    }

    #[test]
    fn rejects_unknown_format_and_missing_input() {
        let service = FileConversionService::new();
        let err = service
            .convert_image(ConvertImageRequest {
                input: "/definitely/missing.png".into(),
                output: "/tmp/out.png".into(),
                format: "png".into(),
                width: None,
                height: None,
            })
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::NotFound);
        let dir = unique_temp_dir("test");
        std::fs::create_dir_all(&dir).unwrap();
        let input = dir.join("a.txt");
        std::fs::write(&input, "hello").unwrap();
        let err = service
            .convert_document(ConvertDocumentRequest {
                input: input.to_string_lossy().into_owned(),
                output: dir.join("out.bin").to_string_lossy().into_owned(),
                format: "bin".into(),
            })
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::Unsupported);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
